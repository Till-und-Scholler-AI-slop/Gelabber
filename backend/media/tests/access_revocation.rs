//! Negative wire authorization regressions; unique local Redis test keys only.
//!
//! What they hold media to (the API mints tickets in `api/src/media.rs`):
//! a ticket is consumed in one Redis Lua operation (GETDEL, envelope check,
//! member and channel generation, exact session user, expiry against Redis
//! time), so an invalid ticket is used up as well. Join checks the authority
//! again after the room's router exists, and every joined peer checks it once
//! a second; each of these Redis calls has a 500 ms deadline. Only a
//! successful check refreshes demand (EX 35); media never renews the session
//! lease and never deletes demand when one tab leaves.
//!
//! A missing authority, a stale generation or an expired session removes the
//! peer and its publications with `unauthorized`. A check that fails (Redis
//! error, draining pool) removes it with `gone`, so the client rejoins with a
//! new ticket. Both are terminal: the server then closes the WebSocket, and
//! the negative clients here never leave on their own.
use futures_util::{SinkExt, StreamExt};
use gelabber_media::{AppState, Config, app};
use serde_json::json;
use std::time::Duration;
use uuid::Uuid;

async fn serve() -> (
    std::net::SocketAddr,
    redis::Client,
    std::sync::Arc<gelabber_media::sfu::Sfu>,
) {
    serve_at(std::env::var("REDIS_URL").expect("isolated REDIS_URL required")).await
}
async fn serve_at(
    url: String,
) -> (
    std::net::SocketAddr,
    redis::Client,
    std::sync::Arc<gelabber_media::sfu::Sfu>,
) {
    let config = Config::from_source(|key| match key {
        "REDIS_URL" => Some(url.clone()),
        "MEDIA_ICE_BIND" => Some("127.0.0.1:0".into()),
        "TURN_URLS" => Some("stun:127.0.0.1:3478".into()),
        _ => None,
    })
    .unwrap();
    let state = AppState::from_config(&config).await.unwrap();
    let redis = state.redis.clone();
    let sfu = state.sfu.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app(state)).await.unwrap();
    });
    (addr, redis, sfu)
}

#[tokio::test]
async fn legacy_envelope_is_consumed_and_rejected_on_real_websocket() {
    let (addr, redis, sfu) = serve().await;
    let code = gelabber_shared::ticket::generate();
    let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
    let key = gelabber_shared::ticket::redis_key(&code);
    let _: () = redis::cmd("SET")
        .arg(&key)
        .arg(
            json!({"u": Uuid::new_v4(), "s": Uuid::new_v4(), "c": Uuid::new_v4(), "g": true})
                .to_string(),
        )
        .arg("EX")
        .arg(30)
        .query_async(&mut conn)
        .await
        .unwrap();
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/media/ws"))
        .await
        .unwrap();
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        json!({"op":"j", "id":1, "v":4,"tk":code})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let response = tokio::time::timeout(ENDS_WITHIN, ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(response.to_text().unwrap()).unwrap();
    assert_eq!(
        value["e"], "unauthorized",
        "legacy envelope must not attach: {value}"
    );
    assert_eq!(sfu.room_count(), 0);
    let left: Option<String> = redis::cmd("GET")
        .arg(&key)
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(left.is_none(), "invalid ticket is still one-use");
}

struct Authority {
    claim: gelabber_shared::ticket::AuthorizedTicketClaim,
    redis: redis::Client,
}
impl Authority {
    async fn new(redis: &redis::Client) -> Self {
        use gelabber_shared::ticket::{AuthorizedTicketClaim, TicketAuthorization, TicketClaim};
        let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
        let now: (u64, u64) = redis::cmd("TIME").query_async(&mut conn).await.unwrap();
        let claim = AuthorizedTicketClaim {
            claim: TicketClaim {
                u: Uuid::new_v4(),
                s: Uuid::new_v4(),
                c: Uuid::new_v4(),
                g: true,
                a: true,
                v: true,
                h: true,
                m: false,
            },
            auth: TicketAuthorization {
                session: Uuid::new_v4().simple().to_string().repeat(2),
                expires_at: now.0 + 60,
                member: Uuid::new_v4(),
                channel: Uuid::new_v4(),
            },
        };
        let authority = Self {
            claim,
            redis: redis.clone(),
        };
        authority.install().await;
        authority
    }
    fn keys(&self) -> Vec<String> {
        use gelabber_shared::ticket::*;
        vec![
            member_authority_key(self.claim.claim.s, self.claim.claim.u),
            channel_authority_key(self.claim.claim.c),
            session_authority_key(&self.claim.auth.session),
            media_demand_key(&self.claim.auth.session),
        ]
    }
    async fn set(&self, key: &str, value: &str) {
        let mut conn = self.redis.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("SET")
            .arg(key)
            .arg(value)
            .query_async(&mut conn)
            .await
            .unwrap();
    }
    /// Writes the authority keys. The session lease has no TTL here, as if
    /// the API kept renewing it: only what a test changes ends a peer, and
    /// a check that misses its cause cannot pass by the lease running out.
    async fn install(&self) {
        let keys = self.keys();
        self.set(&keys[0], &self.claim.auth.member.to_string())
            .await;
        self.set(&keys[1], &self.claim.auth.channel.to_string())
            .await;
        self.set(&keys[2], &self.claim.claim.u.to_string()).await;
    }
    /// The session lease as the API writes it, ending after `ms` unless
    /// renewed.
    async fn lease_for(&self, ms: u64) {
        let mut conn = self.redis.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("SET")
            .arg(&self.keys()[2])
            .arg(self.claim.claim.u.to_string())
            .arg("PX")
            .arg(ms)
            .query_async(&mut conn)
            .await
            .unwrap();
    }
    async fn mint(&self) -> String {
        let code = gelabber_shared::ticket::generate();
        let mut conn = self.redis.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("SET")
            .arg(gelabber_shared::ticket::redis_key(&code))
            .arg(serde_json::to_string(&self.claim).unwrap())
            .arg("EX")
            .arg(30)
            .query_async(&mut conn)
            .await
            .unwrap();
        code
    }
    async fn cleanup(&self) {
        let mut conn = self.redis.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("DEL")
            .arg(self.keys())
            .query_async(&mut conn)
            .await
            .unwrap();
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
async fn join(addr: std::net::SocketAddr, code: &str) -> (Socket, serde_json::Value) {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/media/ws"))
        .await
        .unwrap();
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        json!({"op":"j","id":1,"v":4,"tk":code}).to_string().into(),
    ))
    .await
    .unwrap();
    let response = tokio::time::timeout(ENDS_WITHIN, ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let value = serde_json::from_str(response.to_text().unwrap()).unwrap();
    (ws, value)
}
/// How long a test waits for the server: for an answer, or to end a peer.
/// It only ends a hung test: the checks run every second, and the session
/// lease does not run out unless the test says so ([`Authority::lease_for`]).
const ENDS_WITHIN: Duration = Duration::from_secs(10);
async fn revoked(ws: &mut Socket) {
    terminal(ws, "unauthorized").await
}
async fn terminal(ws: &mut Socket, expected: &str) {
    tokio::time::timeout(ENDS_WITHIN, async {
        loop {
            let msg = ws
                .next()
                .await
                .expect("server must send revocation")
                .unwrap();
            if msg.is_text() {
                let value: serde_json::Value =
                    serde_json::from_str(msg.to_text().unwrap()).unwrap();
                if let Some(code) = value["e"].as_str() {
                    assert_eq!(code, expected, "terminal frame");
                    break;
                }
            }
        }
        assert!(
            matches!(
                ws.next().await,
                Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_))) | None
            ),
            "server closes without voluntary client leave"
        );
    })
    .await
    .expect("bounded server-side revocation");
}
/// Waits until the server has no room left.
async fn rooms_closed(sfu: &gelabber_media::sfu::Sfu) {
    tokio::time::timeout(ENDS_WITHIN, async {
        while sfu.room_count() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("every room closes");
}
/// Waits until the server counts `count` peers (`gelabber_media_peers`):
/// a peer that left is gone from it once its leave ran.
async fn peers_left(sfu: &gelabber_media::sfu::Sfu, count: usize) {
    let peers = || {
        sfu.metrics_text()
            .lines()
            .find_map(|line| line.strip_prefix("gelabber_media_peers "))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .expect("gelabber_media_peers in the metrics")
    };
    tokio::time::timeout(ENDS_WITHIN, async {
        while peers() != count {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the peer's leave runs");
}
/// Reads up to the first error frame and returns its code; a Close or EOF
/// before it fails. The server must close right after that frame.
async fn terminal_before_close(ws: &mut Socket) -> String {
    use tokio_tungstenite::tungstenite::Message;
    tokio::time::timeout(ENDS_WITHIN, async {
        let code = loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                    if let Some(code) = value["e"].as_str() {
                        break code.to_owned();
                    }
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("socket ended before its terminal frame: {other:?}"),
            }
        };
        assert!(
            matches!(ws.next().await, Some(Ok(Message::Close(_))) | None),
            "server closes right after the terminal frame"
        );
        code
    })
    .await
    .expect("bounded terminal frame and Close")
}

#[tokio::test]
async fn rejects_consumed_ticket_after_authority_rotation_and_allows_immediate_rejoin() {
    let (addr, redis, sfu) = serve().await;
    let mut authority = Authority::new(&redis).await;
    let old = authority.mint().await;
    let (mut ws, value) = join(addr, &old).await;
    assert_eq!(value["op"], "result");
    let (_, replay) = join(addr, &old).await;
    assert_eq!(replay["e"], "unauthorized");
    let outstanding = authority.mint().await;
    authority.claim.auth.member = Uuid::new_v4();
    authority.install().await;
    revoked(&mut ws).await;
    let (_, stale) = join(addr, &outstanding).await;
    assert_eq!(stale["e"], "unauthorized");
    // A ticket of the new member generation rejoins immediately.
    let fresh = authority.mint().await;
    let (mut next, accepted) = join(addr, &fresh).await;
    assert_eq!(accepted["op"], "result");
    next.close(None).await.unwrap();
    authority.cleanup().await;
    rooms_closed(&sfu).await;
}

#[tokio::test]
async fn channel_rotation_revokes_open_peer_and_old_unconsumed_ticket() {
    let (addr, redis, _) = serve().await;
    let authority = Authority::new(&redis).await;
    let (mut ws, value) = join(addr, &authority.mint().await).await;
    assert_eq!(value["op"], "result");
    let outstanding = authority.mint().await;
    authority
        .set(&authority.keys()[1], &Uuid::new_v4().to_string())
        .await;
    revoked(&mut ws).await;
    let (_, stale) = join(addr, &outstanding).await;
    assert_eq!(stale["e"], "unauthorized");
    authority.cleanup().await;
}

#[tokio::test]
async fn exact_session_logout_does_not_revoke_second_session_of_same_user() {
    let (addr, redis, _) = serve().await;
    let a = Authority::new(&redis).await;
    let mut b = Authority::new(&redis).await;
    b.cleanup().await;
    b.claim.claim = a.claim.claim.clone();
    b.claim.auth.member = a.claim.auth.member;
    b.claim.auth.channel = a.claim.auth.channel;
    b.install().await;
    let (mut first, value) = join(addr, &a.mint().await).await;
    assert_eq!(value["op"], "result");
    let (mut second, value) = join(addr, &b.mint().await).await;
    assert_eq!(value["op"], "result");
    let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
    let _: () = redis::cmd("DEL")
        .arg(&a.keys()[2])
        .query_async(&mut conn)
        .await
        .unwrap();
    revoked(&mut first).await;
    second
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({"op":"transport","id":2,"direction":"recv"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let msg = tokio::time::timeout(ENDS_WITHIN, second.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(msg.to_text().unwrap()).unwrap()["op"],
        "result",
        "second exact session remains authorized"
    );
    second.close(None).await.unwrap();
    a.cleanup().await;
    b.cleanup().await;
}

#[tokio::test]
async fn authority_lease_expiry_closes_open_peer() {
    let (addr, redis, sfu) = serve().await;
    let authority = Authority::new(&redis).await;
    authority.lease_for(3000).await;
    let (mut ws, value) = join(addr, &authority.mint().await).await;
    assert_eq!(value["op"], "result");
    revoked(&mut ws).await;
    // Ended for the lease that ran out, the only key that changed.
    let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
    let lease: Option<String> = redis::cmd("GET")
        .arg(&authority.keys()[2])
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(lease, None);
    rooms_closed(&sfu).await;
    authority.cleanup().await;
}

#[tokio::test]
async fn peer_refreshes_demand_without_renewing_session_and_keeps_other_tab_demand() {
    let (addr, redis, sfu) = serve().await;
    let authority = Authority::new(&redis).await;
    let (mut a, value) = join(addr, &authority.mint().await).await;
    assert_eq!(value["op"], "result");
    let (mut b, value) = join(addr, &authority.mint().await).await;
    assert_eq!(value["op"], "result");
    let keys = authority.keys();
    let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
    let _: () = redis::cmd("EXPIRE")
        .arg(&keys[3])
        .arg(1)
        .query_async(&mut conn)
        .await
        .unwrap();
    // The peers' next check refreshes the demand (`EX 35`).
    tokio::time::timeout(ENDS_WITHIN, async {
        loop {
            let demand: i64 = redis::cmd("TTL")
                .arg(&keys[3])
                .query_async(&mut conn)
                .await
                .unwrap();
            if demand >= 33 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the peers refresh their demand");
    // The lease has no TTL here: a renewal by media would have set one.
    let lease: i64 = redis::cmd("PTTL")
        .arg(&keys[2])
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(lease, -1, "media must not renew API authority");
    a.close(None).await.unwrap();
    peers_left(&sfu, 1).await;
    let demand: Option<String> = redis::cmd("GET")
        .arg(&keys[3])
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(demand.as_deref(), Some("1"));
    b.close(None).await.unwrap();
    authority.cleanup().await;
}

#[tokio::test]
async fn absolute_expiry_and_malformed_authorization_never_attach() {
    let (addr, redis, sfu) = serve().await;
    let authority = Authority::new(&redis).await;
    let now: (u64, u64) = redis::cmd("TIME")
        .query_async(&mut redis.get_multiplexed_async_connection().await.unwrap())
        .await
        .unwrap();
    let raw = serde_json::to_value(&authority.claim).unwrap();
    let mut expired = raw.clone();
    expired["auth"]["expires_at"] = json!(now.0 - 1);
    let mut wrong_user = raw.clone();
    wrong_user["u"] = json!(Uuid::new_v4());
    let mut invalid_hash = raw.clone();
    invalid_hash["auth"]["session"] = json!("F".repeat(64));
    let mut nil_nonce = raw.clone();
    nil_nonce["auth"]["member"] = json!(Uuid::nil());
    let mut missing = raw.clone();
    missing.as_object_mut().unwrap().remove("auth");
    let mut imprecise = raw.clone();
    imprecise["auth"]["expires_at"] = json!(9_007_199_254_740_992u64);
    for raw in [
        expired,
        wrong_user,
        invalid_hash,
        nil_nonce,
        missing,
        imprecise,
    ] {
        let code = gelabber_shared::ticket::generate();
        let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("SET")
            .arg(gelabber_shared::ticket::redis_key(&code))
            .arg(raw.to_string())
            .arg("EX")
            .arg(30)
            .query_async(&mut conn)
            .await
            .unwrap();
        let (_, value) = join(addr, &code).await;
        assert_eq!(value["e"], "unauthorized");
    }
    assert_eq!(sfu.room_count(), 0);
    authority.cleanup().await;
}

#[tokio::test]
async fn consumed_grant_is_rechecked_before_sfu_attach() {
    let (_, redis, sfu) = serve().await;
    let authority = Authority::new(&redis).await;
    let consumed = gelabber_media::ticket::consume(&redis, &authority.mint().await)
        .await
        .unwrap()
        .unwrap();
    authority
        .set(&authority.keys()[0], &Uuid::new_v4().to_string())
        .await;
    let (out, _) = tokio::sync::mpsc::channel(64);
    assert!(matches!(
        sfu.join_authorized_version(consumed, 4, out).await,
        Err(gelabber_media::error::SfuError::Revoked)
    ));
    assert_eq!(sfu.room_count(), 0);
    authority.cleanup().await;
}

/// Joins `authority`'s claim straight into the SFU, without a ticket.
async fn join_claim(
    sfu: &std::sync::Arc<gelabber_media::sfu::Sfu>,
    authority: &Authority,
    held: &mut Vec<tokio::sync::mpsc::Receiver<gelabber_media::protocol::ServerFrame>>,
) -> Result<gelabber_media::sfu::PeerId, gelabber_media::error::SfuError> {
    let (out, rx) = tokio::sync::mpsc::channel(64);
    held.push(rx);
    sfu.join_authorized_version(authority.claim.clone(), 4, out)
        .await
}

#[tokio::test]
async fn one_user_holds_at_most_eight_peers_and_gets_them_back_on_leave() {
    let (addr, redis, sfu) = serve().await;
    let first = Authority::new(&redis).await;
    // A second channel of the same user counts towards the same share.
    let mut second = Authority::new(&redis).await;
    second.cleanup().await;
    second.claim.claim.u = first.claim.claim.u;
    second.claim.claim.s = first.claim.claim.s;
    second.claim.auth.member = first.claim.auth.member;
    second.install().await;
    let mut held = Vec::new();
    let mut peers = Vec::new();
    for _ in 0..4 {
        peers.push(join_claim(&sfu, &first, &mut held).await.unwrap());
        join_claim(&sfu, &second, &mut held).await.unwrap();
    }
    assert!(matches!(
        join_claim(&sfu, &first, &mut held).await,
        Err(gelabber_media::error::SfuError::TooManyDevices)
    ));
    let (_ws, refused) = join(addr, &first.mint().await).await;
    assert_eq!(
        refused,
        json!({"op":"err","id":1,"e":"unavailable","detail":"too_many_devices"})
    );
    sfu.leave(peers[0], first.claim.claim.c).await;
    join_claim(&sfu, &first, &mut held).await.unwrap();
    first.cleanup().await;
    second.cleanup().await;
}

#[tokio::test]
async fn a_room_holds_at_most_256_peers() {
    let (addr, redis, sfu) = serve().await;
    let room = Authority::new(&redis).await;
    let mut held = Vec::new();
    let mut members = Vec::new();
    for _ in 0..256 {
        let mut member = Authority::new(&redis).await;
        member.cleanup().await;
        member.claim.claim.c = room.claim.claim.c;
        member.claim.auth.channel = room.claim.auth.channel;
        member.install().await;
        join_claim(&sfu, &member, &mut held).await.unwrap();
        members.push(member);
    }
    assert!(matches!(
        join_claim(&sfu, &room, &mut held).await,
        Err(gelabber_media::error::SfuError::RoomFull)
    ));
    let (_ws, refused) = join(addr, &room.mint().await).await;
    assert_eq!(
        refused,
        json!({"op":"err","id":1,"e":"unavailable","detail":"room_full"})
    );
    for member in &members {
        member.cleanup().await;
    }
    room.cleanup().await;
}

#[tokio::test]
async fn absolute_session_expiry_revokes_even_while_lease_still_exists() {
    let (addr, redis, _) = serve().await;
    let mut authority = Authority::new(&redis).await;
    let mut conn = redis.get_multiplexed_async_connection().await.unwrap();
    let now: (u64, u64) = redis::cmd("TIME").query_async(&mut conn).await.unwrap();
    authority.claim.auth.expires_at = now.0 + 2;
    let (mut ws, value) = join(addr, &authority.mint().await).await;
    assert_eq!(value["op"], "result");
    revoked(&mut ws).await;
    let lease: Option<String> = redis::cmd("GET")
        .arg(&authority.keys()[2])
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(
        lease,
        Some(authority.claim.claim.u.to_string()),
        "absolute expiration is enforced while the lease lives"
    );
    authority.cleanup().await;
}

#[tokio::test]
async fn redis_failure_removes_open_peer_and_refuses_new_ticket_as_gone_without_affecting_control()
{
    let url = std::env::var("REDIS_URL").unwrap();
    let upstream = redis::Client::open(url.clone()).unwrap();
    let connection_info = upstream.get_connection_info();
    let redis::ConnectionAddr::Tcp(host, port) = connection_info.addr() else {
        panic!("local TCP Redis required");
    };
    let target = (host.clone(), *port);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = listener.local_addr().unwrap();
    let (cut, mut stop) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = stop.changed() => break,
                incoming = listener.accept() => {
                    let (mut client, _) = incoming.unwrap();
                    let target = target.clone(); let mut stop = stop.clone();
                    tokio::spawn(async move {
                        let mut upstream = tokio::net::TcpStream::connect(target).await.unwrap();
                        tokio::select! {
                            _ = stop.changed() => {},
                            _ = tokio::io::copy_bidirectional(&mut client, &mut upstream) => {},
                        }
                    });
                }
            }
        }
    });
    let (addr, proxy_redis, sfu) = serve_at(format!("redis://{proxy}")).await;
    let mut authority = Authority::new(&proxy_redis).await;
    let (mut ws, value) = join(addr, &authority.mint().await).await;
    assert_eq!(value["op"], "result");
    let outstanding = authority.mint().await;
    let (control_addr, direct, _) = serve().await;
    let control = Authority::new(&direct).await;
    let (mut control_ws, value) = join(control_addr, &control.mint().await).await;
    assert_eq!(value["op"], "result");
    cut.send_replace(true);
    // A check that could not be made is no revocation: the client rejoins.
    terminal(&mut ws, "gone").await;
    let (_, value) = join(addr, &outstanding).await;
    assert_eq!(value["e"], "gone");
    control_ws
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({"op":"transport","id":2,"direction":"recv"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let message = tokio::time::timeout(ENDS_WITHIN, control_ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(message.to_text().unwrap()).unwrap()["op"],
        "result"
    );
    control_ws.close(None).await.unwrap();
    rooms_closed(&sfu).await;
    authority.redis = upstream;
    authority.cleanup().await;
    control.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shutdown_delivers_gone_before_close_on_every_socket() {
    // Shutdown emits "gone" only after leave removed the peer, so a socket's
    // retirement tick can see the peer gone first. The frame must still
    // arrive before the Close. Worker threads let those ticks run while
    // shutdown is in that gap, but the gap is short: this pins the order on
    // every socket and catches the bare-Close race only by chance.
    let (addr, redis, sfu) = serve().await;
    let mut peers = Vec::new();
    for _ in 0..20 {
        let authority = Authority::new(&redis).await;
        let (ws, value) = join(addr, &authority.mint().await).await;
        assert_eq!(value["op"], "result");
        peers.push((ws, authority));
        // Spread the sockets' 250ms retirement ticks over one period.
        tokio::time::sleep(Duration::from_millis(13)).await;
    }
    sfu.shutdown().await;
    for (ws, _) in &mut peers {
        // A peer that shutdown has not reached yet may be removed by its own
        // authority check, which sees the draining pool: also `gone`.
        assert_eq!(terminal_before_close(ws).await, "gone");
    }
    for (_, authority) in &peers {
        authority.cleanup().await;
    }
}
