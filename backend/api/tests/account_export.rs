//! Data export (#519): `/api/me/export`, its worker and the archive.

use crate::common;

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::time::Duration;

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, RETRY_AFTER};
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use gelabber_api::AppState;
use gelabber_api::account::export;
use gelabber_api::attachments::cleanup;
use gelabber_api::mail::Mailer;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::authenticator::{self, Authenticator};

const PASSWORD: &str = "test-pass-123";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";

/// The export worker is off: the tests build with `export::run_once`, so
/// an export stays as a test left it until then. The storage cleanup
/// worker is off as well, so an archive queued for deletion stays queued
/// while a test counts it (GEL-530).
fn without_worker(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.workers.account_export = None;
    state.workers.storage_cleanup = None;
    state
}

async fn signed_up(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).unwrap()
}

async fn request(client: &mut Client) -> common::Response {
    client
        .send(Method::POST, "/api/me/export", Some(json!({})))
        .await
}

/// Requests an export of the parts in `options` and expects it queued.
async fn request_parts(client: &mut Client, options: Value) {
    let res = client
        .send(Method::POST, "/api/me/export", Some(options))
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
}

async fn status(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/me/export", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn post(client: &mut Client, channel_id: &str, body: Value) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(body),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// Runs the worker's passes until none finds work, then returns the state
/// the account's export ended in.
pub(crate) async fn built(state: &AppState, user_id: Uuid) -> String {
    let mut passes = 0;
    while export::run_once(state).await.unwrap() {
        passes += 1;
        assert!(passes < 10, "the export worker keeps finding work");
    }
    let current: String =
        sqlx::query_scalar("SELECT state FROM account_exports WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert!(
        current != "pending" && current != "running",
        "the export of {user_id} was not built: {current}"
    );
    current
}

/// The archive through the download route, entry by entry.
pub(crate) async fn download(client: &mut Client) -> BTreeMap<String, Vec<u8>> {
    let (status, headers, bytes) = client
        .send_raw(Method::GET, "/api/me/export/download", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "application/zip");
    let disposition = headers[CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        disposition.starts_with("attachment; filename=\"gelabber-export-")
            && disposition.ends_with(".zip\""),
        "{disposition}"
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("a zip archive");
    let mut entries = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        entries.insert(entry.name().unwrap().into_owned(), content);
    }
    entries
}

pub(crate) fn json_entry(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Value {
    serde_json::from_slice(
        entries
            .get(name)
            .unwrap_or_else(|| panic!("{name} missing")),
    )
    .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_request_is_queued_once_and_needs_a_session(pool: PgPool) {
    let state = without_worker(pool);
    let mut anon = Client::from_state(state.clone());
    anon.bootstrap().await;
    let res = anon.send(Method::GET, "/api/me/export", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);

    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    assert_eq!(
        status(&mut ada).await,
        json!({ "export": null, "mail": false, "max_bytes": state.export_max_bytes })
    );
    let res = ada.send(Method::GET, "/api/me/export/download", None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    // Like every mutation, it needs the CSRF token.
    let token = ada.csrf.take();
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    ada.csrf = token;

    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body["mail"], false);
    let queued = &res.body["export"];
    assert_eq!(queued["state"], "pending", "{queued}");
    assert!(queued["requested_at"].is_string());
    for field in [
        "finished_at",
        "expires_at",
        "size_bytes",
        "failure",
        "can_request_at",
    ] {
        assert!(queued[field].is_null(), "{field}");
    }
    assert_eq!(
        queued["options"],
        json!({ "account": true, "messages": true, "files": true, "servers": true })
    );

    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "export_pending");
    // While it is built, too.
    sqlx::query("UPDATE account_exports SET state = 'running'")
        .execute(&state.db)
        .await
        .unwrap();
    let res = request(&mut ada).await;
    assert_eq!(res.body["error"], "export_pending");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_what_the_person_wrote_and_nothing_of_others(pool: PgPool) {
    let mut state = without_worker(pool.clone());
    authenticator::available(&mut state);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    Authenticator::turn_on(&mut ada, PASSWORD).await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let ada_id = uuid(ada.user_id());
    // A status with its emoji and end (GEL-111).
    let status_until = DateTime::from_timestamp(Utc::now().timestamp() + 3600, 0).unwrap();
    let res = ada
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({
                "status_text": "Im Zug", "status_emoji": "🚆",
                "status_until": status_until.to_rfc3339(),
                "profile_effect": "shimmer", "card_frame": "gradient", "card_tinted": true,
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    sqlx::query(
        "INSERT INTO user_passkeys (id, user_id, credential_id, name, credential) \
         VALUES (gen_random_uuid(), $1, '\\x01', 'MacBook', '{\"cred\": \"secret\"}')",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    // Her badge as an operator (GEL-106).
    sqlx::query("INSERT INTO operator_preferences (user_id, profile_badge) VALUES ($1, true)")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO gif_favourites (user_id, slug, gif) VALUES \
         ($1, 'hammer', '{\"slug\": \"hammer\", \"title\": \"Hammer\"}')",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();

    // How her apps show messages (GEL-244).
    let res = ada
        .send(
            Method::PUT,
            "/api/me/display-settings",
            Some(json!({ "reactions": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // A server of Bob's that Ada joins and writes in.
    let res = bob
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body;
    let server_id = id_of(&server);
    let channel_id = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .map(id_of)
        .unwrap();
    let res = bob
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    let code = res.body["code"].as_str().unwrap().to_owned();
    let res = ada
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // The name she goes by there (GEL-91).
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}/members/me"),
            Some(json!({ "nickname": "Ada im Team", "bio": "Plant", "pronouns": "sie" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // And the picture and banner she shows there (GEL-94).
    for field in ["avatar", "banner"] {
        let (status, body) = ada
            .send_bytes(
                Method::PUT,
                &format!("/api/servers/{server_id}/members/me/{field}"),
                "image/png",
                PNG.to_vec(),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    // The first picture, replaced by the second, is a recent avatar.
    let (uploaded, earlier) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(uploaded, StatusCode::OK);
    let earlier = earlier["avatar_url"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .1
        .to_owned();
    let (uploaded, _) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(uploaded, StatusCode::OK);

    let signed = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({ "filename": "cat.png", "content_type": "image/png", "size": PNG.len() })),
        )
        .await;
    assert_eq!(signed.status, StatusCode::CREATED, "{}", signed.body);
    let file_id = id_of(&signed.body);
    ada.store
        .put(&format!("att/{file_id}"), "image/png", PNG.to_vec())
        .await
        .unwrap();
    // A name that would leave its folder, as an older client may have stored.
    sqlx::query("UPDATE attachments SET filename = '../sub\\cat.png' WHERE id = $1")
        .bind(uuid(&file_id))
        .execute(&pool)
        .await
        .unwrap();
    let first = post(&mut ada, &channel_id, json!({ "content": "erste" })).await;
    let bobs = post(
        &mut bob,
        &channel_id,
        json!({ "content": "geheim von bob" }),
    )
    .await;
    let second = post(
        &mut ada,
        &channel_id,
        json!({
            "content": "mit bild",
            "attachment_ids": [file_id],
            "attachment_descriptions": { file_id.clone(): "Eine graue Katze" },
            "reply_to": id_of(&bobs),
        }),
    )
    .await;
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/messages/{}/reactions/%F0%9F%91%8D", id_of(&bobs)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let saved = format!("/api/me/bookmarks/{}", id_of(&bobs));
    let res = ada.send(Method::PUT, &saved, Some(json!({}))).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    ada.befriend(bob.user_id()).await;
    let res = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let dm = id_of(&res.body);
    let in_dm = post(&mut ada, &dm, json!({ "content": "hallo bob" })).await;
    let poll = json!({ "question": "Kino?", "answers": ["ja", "nein"], "duration_hours": 24 });
    let own_poll = post(&mut ada, &dm, json!({ "poll": poll })).await;
    let voted = ada
        .send(
            Method::PUT,
            &format!("/api/messages/{}/poll/votes/1", id_of(&own_poll)),
            None,
        )
        .await;
    assert_eq!(voted.status, StatusCode::OK, "{}", voted.body);
    let answer = post(&mut bob, &dm, json!({ "content": "bobs antwort" })).await;
    // Ada pins in the DM and opens the channel's pin list, Bob the reverse.
    for (client, pinned_in, pinned, opened) in [
        (&mut ada, &dm, &answer, &channel_id),
        (&mut bob, &channel_id, &first, &dm),
    ] {
        for path in [
            format!("/api/channels/{pinned_in}/pins/{}", id_of(pinned)),
            format!("/api/channels/{opened}/pins/seen"),
        ] {
            let res = client.send(Method::PUT, &path, None).await;
            assert_eq!(res.status, StatusCode::NO_CONTENT, "{path} {}", res.body);
        }
    }
    // The name Ada gives Bob for herself goes with her account (GEL-313),
    // the one Bob gives her does not.
    let bob_id = bob.user_id().to_owned();
    for (client, friend, nickname) in [
        (&mut ada, bob_id, "Bobbele"),
        (&mut bob, ada_id.to_string(), "Adalein"),
    ] {
        let res = client
            .send(
                Method::PUT,
                &format!("/api/users/{friend}/nickname"),
                Some(json!({ "nickname": nickname })),
            )
            .await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    // Whom Ada takes requests from goes with the account (GEL-320).
    let res = ada
        .send(
            Method::PUT,
            "/api/privacy",
            Some(
                json!({ "message_requests": false, "friend_requests": "code",
                         "card_friends_only": true }),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // The clock she reads times on, too (GEL-260).
    let res = ada
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "time_format": "h23" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Whom Ada blocks goes with the account (#565). Blocking ends a
    // friendship, so the block goes to someone else than Bob.
    let cleo = signed_up(&state, "cleo@example.com", "Cleo").await;
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", cleo.user_id()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(built(&state, ada_id).await, "ready");

    let view = status(&mut ada).await;
    let export = &view["export"];
    assert_eq!(export["state"], "ready", "{view}");
    assert!(export["finished_at"].is_string() && export["expires_at"].is_string());

    let entries = download(&mut ada).await;
    assert_eq!(
        export["size_bytes"].as_u64().unwrap(),
        sqlx::query_scalar::<_, i64>("SELECT size_bytes FROM account_exports")
            .fetch_one(&pool)
            .await
            .unwrap() as u64
    );
    let server_file = format!("messages/servers/{server_id}/{channel_id}.json");
    let dm_file = format!("messages/dms/{dm}.json");
    let attachment_path = format!("files/{file_id}/_sub_cat.png");
    let recent_path = format!("profile/recent-avatars/{earlier}.png");
    let server_pictures =
        ["avatar", "banner"].map(|field| format!("profile/servers/{server_id}/{field}.png"));
    let names: Vec<&str> = entries.keys().map(String::as_str).collect();
    let mut expected = vec![
        "README.txt",
        "account.json",
        "profile/avatar.png",
        recent_path.as_str(),
        server_pictures[0].as_str(),
        server_pictures[1].as_str(),
        server_file.as_str(),
        attachment_path.as_str(),
        dm_file.as_str(),
        "reactions.json",
        "poll_votes.json",
        "bookmarks.json",
        "pins.json",
        "feedback.json",
        "operator_messages.json",
    ];
    expected.sort();
    assert_eq!(names, expected);

    // Other people's messages appear nowhere.
    for (name, content) in &entries {
        let text = String::from_utf8_lossy(content);
        assert!(!text.contains("geheim von bob"), "{name}");
        assert!(!text.contains("bobs antwort"), "{name}");
        assert!(!text.contains("Adalein"), "{name}");
        assert!(!text.contains("password"), "{name}");
    }

    assert!(String::from_utf8_lossy(&entries["README.txt"]).starts_with("Gelabber-Datenexport"));
    assert_eq!(entries["profile/avatar.png"], PNG);
    assert_eq!(entries[&recent_path], PNG);
    assert_eq!(entries[&attachment_path], PNG);

    let account = json_entry(&entries, "account.json");
    assert_eq!(account["id"], ada.user_id());
    assert_eq!(account["email"], "ada@example.com");
    assert_eq!(account["name"], "Ada");
    assert!(
        account["username"].as_str().unwrap().starts_with("ada"),
        "{account}"
    );
    assert_eq!(account["locale"], "de");
    assert_eq!(account["time_format"], "h23");
    assert_eq!(account["live_notices"], true);
    assert_eq!(account["message_requests"], false, "{account}");
    assert_eq!(account["friend_requests_from"], "code", "{account}");
    assert_eq!(account["card_friends_only"], true, "{account}");
    assert_eq!(account["operator_badge"], true, "{account}");
    assert_eq!(account["typing_style"], "dots");
    assert_eq!(account["status_text"], "Im Zug", "{account}");
    assert_eq!(account["status_emoji"], "🚆", "{account}");
    assert_eq!(account["profile_effect"], "shimmer", "{account}");
    assert_eq!(account["card_frame"], "gradient", "{account}");
    assert_eq!(account["card_tinted"], true, "{account}");
    let until: DateTime<Utc> = account["status_until"].as_str().unwrap().parse().unwrap();
    assert_eq!(until, status_until);
    assert_eq!(account["servers"].as_array().unwrap().len(), 1);
    assert_eq!(account["servers"][0]["id"], server_id.as_str());
    // GEL-288: she wrote there this week.
    let weeks: Vec<chrono::NaiveDate> =
        serde_json::from_value(account["active_weeks"][0]["weeks"].clone()).unwrap();
    assert_eq!(account["active_weeks"][0]["server_id"], server_id.as_str());
    assert_eq!(account["active_weeks"][0]["server_name"], "Team");
    assert_eq!(weeks.len(), 1, "{account}");
    assert!((Utc::now().date_naive() - weeks[0]).num_days() < 8);
    assert_eq!(account["servers"][0]["owner"], false);
    assert_eq!(account["servers"][0]["name"], "Team");
    assert_eq!(account["servers"][0]["nickname"], "Ada im Team");
    assert_eq!(account["servers"][0]["bio"], "Plant");
    assert_eq!(account["servers"][0]["pronouns"], "sie");
    for picture in &server_pictures {
        assert_eq!(entries[picture], PNG);
    }
    assert_eq!(account["friends"][0]["id"], bob.user_id());
    assert_eq!(account["friends"][0]["name"], "Bob");
    assert!(
        account["friend_requests"]["incoming"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(account["sessions"][0]["client"].is_string());
    assert!(account["sessions"][0].get("version").is_some());
    assert!(account["sessions"][0].get("token_hash").is_none());
    assert!(account.get("password_hash").is_none());
    assert!(account["two_factor_since"].is_string());
    // A passkey's name and dates; its credential is a key to the account.
    let passkey = &account["passkeys"][0];
    assert_eq!(passkey["name"], "MacBook", "{account}");
    assert!(passkey["created_at"].is_string() && passkey["last_used_at"].is_null());
    assert_eq!(passkey.as_object().unwrap().len(), 3, "{passkey}");
    assert_eq!(
        account["display_settings"],
        json!({ "autoplay_gifs": true, "link_previews": true, "reactions": false }),
        "{account}"
    );
    let favourite = &account["gif_favourites"][0];
    assert_eq!(favourite["gif"]["title"], "Hammer", "{account}");
    assert!(favourite["created_at"].is_string(), "{favourite}");
    assert!(!account.to_string().contains("secret"));
    assert_eq!(account["invites"], json!([]));
    assert_eq!(account["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(account["blocks"][0]["id"], cleo.user_id());
    assert_eq!(account["blocks"][0]["name"], "Cleo");
    let recent = account["recent_avatars"].as_array().unwrap();
    assert_eq!(recent.len(), 1, "{account}");
    assert_eq!(recent[0]["file"], earlier.as_str());
    assert!(recent[0]["replaced_at"].is_string(), "{account}");
    let nicknames = account["nicknames"].as_array().unwrap();
    assert_eq!(nicknames.len(), 1, "{account}");
    assert_eq!(nicknames[0]["id"], bob.user_id());
    assert_eq!(nicknames[0]["name"], "Bob");
    assert_eq!(nicknames[0]["nickname"], "Bobbele");
    assert!(nicknames[0]["updated_at"].is_string());

    let channel = json_entry(&entries, &server_file);
    assert_eq!(channel["channel"]["id"], channel_id.as_str());
    assert_eq!(channel["channel"]["kind"], "text");
    assert_eq!(channel["channel"]["server"]["id"], server_id.as_str());
    assert_eq!(channel["channel"]["server"]["name"], "Team");
    assert!(channel["channel"]["peer"].is_null());
    let messages = channel["messages"].as_array().unwrap();
    let ids: Vec<&str> = messages.iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [id_of(&first), id_of(&second)]);
    assert_eq!(messages[0]["content"], "erste");
    assert_eq!(messages[0]["attachments"], json!([]));
    assert_eq!(messages[1]["reply_to"], id_of(&bobs).as_str());
    assert_eq!(
        messages[1]["attachments"],
        json!([{
            "id": file_id,
            "filename": "../sub\\cat.png",
            "content_type": "image/png",
            "size_bytes": PNG.len(),
            "description": "Eine graue Katze",
            "spoiler": false,
            "voice": null,
            "path": attachment_path,
        }])
    );

    let dm_channel = json_entry(&entries, &dm_file);
    assert_eq!(dm_channel["channel"]["kind"], "dm");
    assert!(dm_channel["channel"]["server"].is_null());
    assert_eq!(dm_channel["channel"]["peer"]["id"], bob.user_id());
    assert_eq!(dm_channel["channel"]["peer"]["name"], "Bob");
    let dm_messages = dm_channel["messages"].as_array().unwrap();
    assert_eq!(dm_messages.len(), 2);
    assert_eq!(dm_messages[0]["id"], id_of(&in_dm).as_str());
    assert_eq!(dm_messages[0]["poll"], Value::Null);
    assert_eq!(dm_messages[1]["content"], "Kino?");
    assert_eq!(
        dm_messages[1]["poll"]["answers"],
        json!([{ "text": "ja", "votes": 0 }, { "text": "nein", "votes": 1 }])
    );

    let votes = json_entry(&entries, "poll_votes.json");
    assert_eq!(votes.as_array().unwrap().len(), 1);
    assert_eq!(votes[0]["message_id"], id_of(&own_poll).as_str());
    assert_eq!(votes[0]["answer"], "nein");

    assert_eq!(
        json_entry(&entries, "reactions.json"),
        json!([{ "message_id": id_of(&bobs), "channel_id": channel_id, "emoji": "👍" }])
    );

    let saved = json_entry(&entries, "bookmarks.json");
    assert_eq!(saved.as_array().unwrap().len(), 1, "{saved}");
    assert_eq!(saved[0]["message_id"], id_of(&bobs).as_str());
    assert_eq!(saved[0]["channel_id"], channel_id.as_str());
    assert!(saved[0]["remind_at"].is_null() && saved[0]["created_at"].is_string());

    let (pinned_at, seen_at): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT pinned_at FROM message_pins WHERE pinned_by = $1), \
                (SELECT seen_at FROM pin_views WHERE user_id = $1)",
    )
    .bind(ada_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        json_entry(&entries, "pins.json"),
        json!({
            "pins": [{ "message_id": id_of(&answer), "channel_id": dm, "pinned_at": pinned_at }],
            "views": [{ "channel_id": channel_id, "seen_at": seen_at }],
        })
    );
}

/// An animated avatar goes with its still (GEL-330): `{name}.png` and
/// `{name}-animated.gif`, current and recent alike.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_both_objects_of_animated_avatars(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    let gif = common::pictures::gif(64, 64, 2);
    let mut files = Vec::new();
    for _ in 0..2 {
        let (status, body) = ada
            .send_bytes(Method::PUT, "/api/me/avatar", "image/gif", gif.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let url = body["avatar_url"].as_str().unwrap();
        let avatar = gelabber_api::avatars::UploadedAvatar::parse(url).unwrap();
        assert!(avatar.animated(), "{url}");
        files.push(avatar.file.to_string());
    }
    let earlier = &files[0];

    request_parts(&mut ada, json!({})).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    let still = |name: &str| {
        let bytes = entries
            .get(name)
            .unwrap_or_else(|| panic!("{name} missing"));
        image::load_from_memory(bytes)
            .unwrap()
            .into_rgba8()
            .dimensions()
    };
    assert_eq!(still("profile/avatar.png"), (256, 256));
    assert_eq!(
        still(&format!("profile/recent-avatars/{earlier}.png")),
        (256, 256)
    );
    assert_eq!(entries["profile/avatar-animated.gif"], gif);
    assert_eq!(
        entries[&format!("profile/recent-avatars/{earlier}-animated.gif")],
        gif
    );
    let account = json_entry(&entries, "account.json");
    assert_eq!(account["recent_avatars"][0]["file"], earlier.as_str());
    assert_eq!(account["recent_avatars"][0]["animated"], true);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ready_export_waits_a_day_and_a_failed_one_does_not(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(built(&state, ada_id).await, "ready");

    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    assert_eq!(res.body["error"], "rate_limited");
    let wait: u64 = res.headers[RETRY_AFTER].to_str().unwrap().parse().unwrap();
    assert!((24 * 3600 - 60..=24 * 3600).contains(&wait), "{wait}");
    // The status names the same moment.
    let view = status(&mut ada).await["export"].clone();
    let at = |field: &str| view[field].as_str().unwrap().parse::<DateTime<Utc>>();
    assert_eq!(
        at("can_request_at").unwrap() - at("requested_at").unwrap(),
        chrono::Duration::hours(24)
    );

    // A day later the next request replaces it, and its archive goes.
    let key: String = sqlx::query_scalar(
        "UPDATE account_exports SET requested_at = now() - interval '25 hours' \
         RETURNING object_key",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let queued: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM storage_cleanup WHERE object_key = $1")
            .bind(&key)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(queued, 1);

    // A failed export can be requested again at once.
    sqlx::query(
        "UPDATE account_exports SET state = 'failed', claim = NULL, claimed_until = NULL, \
         finished_at = now()",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(status(&mut ada).await["export"]["state"], "failed");
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body["export"]["state"], "pending");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_expired_export_is_swept_and_its_archive_queued(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let key: String = sqlx::query_scalar(
        "UPDATE account_exports SET expires_at = now() - interval '1 second' \
         RETURNING object_key",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(key.starts_with(&format!("exports/{ada_id}/")), "{key}");
    assert!(key.ends_with(".zip"), "{key}");

    // Past its time it is neither shown nor served, also before the sweep.
    assert_eq!(status(&mut ada).await["export"], Value::Null);
    let res = ada.send(Method::GET, "/api/me/export/download", None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    export::sweep(&state).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM account_exports")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let queued: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM storage_cleanup WHERE object_key = $1")
            .bind(&key)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(queued, 1);
    // A new one can be requested at once.
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_retention_setting_decides_how_long_it_stays(pool: PgPool) {
    let mut state = without_worker(pool.clone());
    state.export_retention = Duration::from_secs(3 * 3600);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let hours: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM expires_at - finished_at)::float8 / 3600 FROM account_exports",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((hours - 3.0).abs() < 0.01, "{hours}");
}

/// Ada with a server of her own and one message in it; returns the
/// message's id and channel.
async fn wrote_once(state: &AppState) -> (Client, Uuid, Uuid, Uuid) {
    let mut ada = signed_up(state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let channel_id = res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .map(id_of)
        .unwrap();
    let message = post(
        &mut ada,
        &channel_id,
        json!({ "content": "x".repeat(2000) }),
    )
    .await;
    (ada, ada_id, uuid(&id_of(&message)), uuid(&channel_id))
}

async fn attempts(pool: &PgPool) -> i32 {
    sqlx::query_scalar("SELECT attempts FROM account_exports")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// An archive that would pass `API_EXPORT_MAX_BYTES` fails at once rather
/// than being tried again: the files' sizes are summed before the build.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn files_past_the_size_limit_fail_the_export_at_once(pool: PgPool) {
    let mut state = without_worker(pool.clone());
    state.export_max_bytes = 100_000;
    let (mut ada, ada_id, message_id, channel_id) = wrote_once(&state).await;
    sqlx::query(
        "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, filename, \
             content_type, size_bytes) \
         VALUES ($1, $2, $3, 'att/big', 'big.bin', 'application/octet-stream', 100001)",
    )
    .bind(message_id)
    .bind(channel_id)
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "failed");
    assert_eq!(attempts(&pool).await, 1);
    let view = status(&mut ada).await;
    assert_eq!(view["export"]["state"], "failed", "{view}");
    assert_eq!(view["export"]["failure"], "too_large", "{view}");
    assert_eq!(view["max_bytes"], 100_000, "{view}");

    // Without files the same account fits: its message names the file, which
    // is not in the archive.
    request_parts(&mut ada, json!({ "files": false })).await;
    let view = status(&mut ada).await;
    assert!(view["export"]["failure"].is_null(), "{view}");
    assert_eq!(view["export"]["options"]["files"], false, "{view}");
    assert_eq!(view["export"]["options"]["messages"], true, "{view}");
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    assert!(!entries.keys().any(|name| name.starts_with("files/")));
    let name = entries
        .keys()
        .find(|name| name.starts_with("messages/servers/"))
        .unwrap();
    let file = json_entry(&entries, name)["messages"][0]["attachments"][0].clone();
    assert_eq!(file["filename"], "big.bin", "{file}");
    assert!(file["path"].is_null(), "{file}");
    let readme = String::from_utf8_lossy(&entries["README.txt"]).into_owned();
    assert!(
        readme.contains("nicht enthalten:\n- Gesendete Dateien\n\n"),
        "{readme}"
    );
}

/// Every part on its own: only its entries are in the archive, beside the
/// README. Choosing nothing is refused.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_only_the_chosen_parts(pool: PgPool) {
    let state = without_worker(pool.clone());
    let (mut ada, ada_id, message_id, channel_id) = wrote_once(&state).await;
    let file_id: Uuid = sqlx::query_scalar(
        "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, filename, \
             content_type, size_bytes) \
         VALUES ($1, $2, $3, 'att/cat', 'cat.png', 'image/png', $4) RETURNING id",
    )
    .bind(message_id)
    .bind(channel_id)
    .bind(ada_id)
    .bind(PNG.len() as i64)
    .fetch_one(&pool)
    .await
    .unwrap();
    let image = format!("feedback/{ada_id}/{}", Uuid::new_v4());
    for key in ["att/cat", image.as_str()] {
        state
            .store
            .put(key, "image/png", PNG.to_vec())
            .await
            .unwrap();
    }
    let feedback = feedback_entry(&pool, ada_id, "Es hakt", Some((&image, PNG.len() as i32))).await;
    let server_id: Uuid = sqlx::query_scalar("SELECT id FROM servers")
        .fetch_one(&pool)
        .await
        .unwrap();

    let none = json!({ "account": false, "messages": false, "files": false, "servers": false });
    let res = ada
        .send(Method::POST, "/api/me/export", Some(none.clone()))
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["options"], "required", "{}", res.body);
    assert!(status(&mut ada).await["export"].is_null());

    for (part, mut expected) in [
        (
            "account",
            vec![
                "account.json".to_owned(),
                "feedback.json".to_owned(),
                "operator_messages.json".to_owned(),
            ],
        ),
        (
            "messages",
            vec![
                "bookmarks.json".to_owned(),
                format!("messages/servers/{server_id}/{channel_id}.json"),
                "pins.json".to_owned(),
                "poll_votes.json".to_owned(),
                "reactions.json".to_owned(),
            ],
        ),
        (
            "files",
            vec![
                format!("feedback/{feedback}.png"),
                format!("files/{file_id}/cat.png"),
            ],
        ),
        ("servers", vec![format!("servers/{server_id}.json")]),
    ] {
        let mut options = none.clone();
        options[part] = json!(true);
        request_parts(&mut ada, options).await;
        assert_eq!(built(&state, ada_id).await, "ready", "{part}");
        let entries = download(&mut ada).await;
        expected.insert(0, "README.txt".to_owned());
        assert_eq!(entries.keys().cloned().collect::<Vec<_>>(), expected);
        sqlx::query("DELETE FROM account_exports")
            .execute(&pool)
            .await
            .unwrap();
    }
}

/// GEL-331: the structure of the servers the person owns, without a trace
/// of who else is in them. Servers of others stay out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_structure_of_owned_servers(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bobby").await;
    let ada_id = uuid(ada.user_id());
    let new_server = json!({ "name": "Team" });
    let res = ada
        .send(Method::POST, "/api/servers", Some(new_server.clone()))
        .await;
    let server_id = id_of(&res.body);
    let channels = res.body["channels"].as_array().unwrap();
    let starter = id_of(channels.iter().find(|c| c["kind"] == "text").unwrap());
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({
                "system_channel_id": starter,
                "description": "Unser Team",
                "accent": "#3AA89F",
                "welcome_text": "**Hallo**",
                "rules_text": "Seid nett.",
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    let code = res.body["code"].as_str().unwrap().to_owned();
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Bob's own server, with Ada in it.
    let res = bob
        .send(Method::POST, "/api/servers", Some(new_server))
        .await;
    let foreign = id_of(&res.body);
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)")
        .bind(uuid(&foreign))
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();

    let mut create = async |path: &str, body: Value| {
        let res = ada
            .send(
                Method::POST,
                &format!("/api/servers/{server_id}/{path}"),
                Some(body),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{path}: {}", res.body);
        id_of(&res.body)
    };
    let role = create(
        "roles",
        json!({ "name": "Moderation", "color": "blue", "permissions": ["manage_messages"] }),
    )
    .await;
    let games = create(
        "roles",
        json!({
            "name": "Spiele",
            "color": "green",
            "self_assignable": true,
            "description": "Für Spieleabende",
        }),
    )
    .await;
    let category = create("categories", json!({ "name": "Intern" })).await;
    let channel = create(
        "channels",
        json!({
            "name": "leitung",
            "kind": "text",
            "category_id": category,
            "limited": true,
            "role_ids": [role],
            "member_ids": [bob.user_id()],
            "content_warning": "adult",
            "topic": format!("Nur **intern**, <@&{role}> fragt <@{}>", bob.user_id()),
        }),
    )
    .await;
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({ "role_ids": [role] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/safety"),
            Some(json!({ "mention_limit": 10, "blocked_name_words": ["spam"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    sqlx::query(
        "INSERT INTO server_listings (server_id, listed, language, topic) \
         VALUES ($1, true, 'de', 'tech')",
    )
    .bind(uuid(&server_id))
    .execute(&pool)
    .await
    .unwrap();

    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/template"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let template = res.body;
    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/acknowledge"),
            Some(json!({ "content_warning": "adult" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/bots"),
            Some(json!({ "name": "Wetter" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let bot = res.body;
    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/webhooks"),
            Some(json!({ "name": "CI" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let webhook = res.body;

    request_parts(&mut ada, json!({})).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    let name = format!("servers/{server_id}.json");
    let servers: Vec<&String> = entries
        .keys()
        .filter(|name| name.starts_with("servers/"))
        .collect();
    assert_eq!(servers, [&name]);

    // Her own links name the roles they give (GEL-127).
    let account = json_entry(&entries, "account.json");
    // Which content notices she confirmed (GEL-264).
    let confirmed = &account["content_acknowledgements"];
    assert_eq!(confirmed.as_array().unwrap().len(), 1, "{confirmed}");
    assert_eq!(confirmed[0]["channel_id"], channel.as_str());
    assert_eq!(confirmed[0]["content_warning"], "adult");
    assert!(confirmed[0]["server_id"].is_null(), "{confirmed}");
    assert!(confirmed[0]["created_at"].is_string(), "{confirmed}");
    assert_eq!(account["invites"][0]["roles"], json!([]));
    assert_eq!(
        account["invites"][1]["roles"],
        json!([{ "id": role, "name": "Moderation" }]),
        "{}",
        account["invites"]
    );
    // And the bots she created (GEL-292).
    assert_eq!(
        account["bots"],
        json!([{
            "id": bot["user_id"],
            "name": "Wetter",
            "server_id": server_id,
            "created_at": bot["created_at"],
            "token_last_used_at": null,
        }])
    );
    // And her webhooks (GEL-337).
    assert_eq!(
        account["webhooks"],
        json!([{
            "id": webhook["id"],
            "name": "CI",
            "server_id": server_id,
            "channel_id": channel,
            "created_at": webhook["created_at"],
        }])
    );

    let server = json_entry(&entries, &name);
    assert_eq!(server["name"], "Team");
    assert_eq!(server["settings"]["description"], "Unser Team");
    assert_eq!(server["settings"]["banner_url"], json!(null));
    assert_eq!(server["settings"]["default_notify_level"], "all");
    assert!(server["settings"]["afk_channel_id"].is_null());
    assert_eq!(server["settings"]["afk_timeout_s"], 900);
    assert_eq!(server["settings"]["system_channel_id"], json!(starter));
    assert_eq!(server["settings"]["welcome"]["text"], "**Hallo**");
    assert_eq!(server["settings"]["join_approval"], false);
    assert_eq!(
        server["settings"]["rules"],
        json!({ "text": "Seid nett.", "required": true, "version": 0 })
    );
    assert_eq!(server["settings"]["mention_limit"], 10);
    assert_eq!(server["settings"]["blocked_name_words"], json!(["spam"]));
    assert!(
        server["settings"]["member_permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("send_messages"))
    );
    assert_eq!(
        server["settings"]["directory"],
        json!({
            "listed": true, "language": "de", "topic": "tech", "join_mode": "request",
            "tag": null, "tag_emoji": null,
        })
    );
    // The template link (GEL-142).
    assert_eq!(server["template"], template);
    assert_eq!(server["roles"][0]["id"], role.as_str());
    assert_eq!(server["roles"][0]["name"], "Moderation");
    assert_eq!(
        server["roles"][0]["permissions"],
        json!(["manage_messages"])
    );
    assert_eq!(server["roles"][0]["self_assignable"], false);
    assert_eq!(server["roles"][1]["self_assignable"], true);
    assert_eq!(server["roles"][1]["description"], "Für Spieleabende");
    assert!(
        server["categories"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == category.as_str() && entry["name"] == "Intern")
    );
    let leitung = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == channel.as_str())
        .unwrap();
    assert_eq!(leitung["name"], "leitung");
    assert_eq!(leitung["kind"], "text");
    assert_eq!(leitung["category_id"], category.as_str());
    assert_eq!(leitung["limited"], true);
    assert_eq!(leitung["role_ids"], json!([role]));
    assert_eq!(leitung["single_members"], 1);
    // Whom a topic mentions is about another member (GEL-186).
    assert_eq!(
        leitung["topic"],
        format!("Nur **intern**, <@&{role}> fragt @…")
    );
    assert_eq!(leitung["content_warning"], "adult");
    assert_eq!(server["settings"]["adult"], false);
    assert_eq!(server["settings"]["accent"], "#3aa89f");

    let text = server.to_string();
    for private in ["bob@example.com", "Bobby", bob.user_id()] {
        assert!(!text.contains(private), "{private}");
    }

    // Which rules Bob accepted, and when, is in his own export (GEL-160).
    let res = bob
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/rules/accept"),
            Some(json!({ "version": 0 })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    // So are his roles, the one Ada gave him and the one he picked
    // (GEL-729). The one Ada holds in his server is not his.
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/{}/roles", bob.user_id()),
            Some(json!({ "role_ids": [role] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/me/roles/{games}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(
            Method::POST,
            &format!("/api/servers/{foreign}/roles"),
            Some(json!({ "name": "Presse", "color": "blue" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = bob
        .send(
            Method::PUT,
            &format!("/api/servers/{foreign}/members/{ada_id}/roles"),
            Some(json!({ "role_ids": [id_of(&res.body)] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // So are the order he gave his servers (GEL-189) and their folders
    // (GEL-192).
    let ids = |servers: &Value| -> Vec<Value> {
        let servers = servers.as_array().unwrap();
        servers.iter().map(|server| server["id"].clone()).collect()
    };
    let mut order = ids(&bob.send(Method::GET, "/api/servers", None).await.body);
    order.reverse();
    let folder = "00000000-0000-4000-8000-00000000f001";
    let res = bob
        .send(
            Method::PUT,
            "/api/users/me/rail",
            Some(json!({ "items": [{ "folder": {
                "id": folder, "name": "Spiele", "color": "teal", "servers": order,
            }}] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    request_parts(&mut bob, json!({})).await;
    assert_eq!(built(&state, uuid(bob.user_id())).await, "ready");
    let account = json_entry(&download(&mut bob).await, "account.json");
    assert_eq!(ids(&account["servers"]), order);
    assert_eq!(
        account["servers"][0]["rail_folder"],
        json!({ "id": folder, "name": "Spiele", "color": "teal" })
    );
    let joined = |id: &str| {
        let servers = account["servers"].as_array().unwrap();
        servers.iter().find(|server| server["id"] == id).unwrap()
    };
    assert_eq!(joined(&server_id)["rules_accepted_version"], 0);
    assert!(joined(&server_id)["rules_accepted_at"].is_string());
    let own = joined(&foreign);
    assert!(own["rules_accepted_version"].is_null(), "{own}");
    assert_eq!(
        joined(&server_id)["roles"],
        json!([
            { "id": role, "name": "Moderation", "self_assignable": false },
            { "id": games, "name": "Spiele", "self_assignable": true },
        ])
    );
    assert_eq!(own["roles"], json!([]));
}

/// The archive file itself refuses to grow past the limit, for messages
/// as much as for files.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_archive_growing_past_the_size_limit_fails_at_once(pool: PgPool) {
    let mut state = without_worker(pool.clone());
    state.export_max_bytes = 2000;
    let (mut ada, ada_id, _, _) = wrote_once(&state).await;
    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "failed");
    assert_eq!(attempts(&pool).await, 1);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "nothing was uploaded");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_ready_mail_goes_out_only_with_mail_on(pool: PgPool) {
    // Mail off: nothing to send, and the page polls instead.
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    request(&mut ada).await;
    assert_eq!(built(&state, uuid(ada.user_id())).await, "ready");

    let mut state = without_worker(pool.clone());
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    let mut bob = Client::from_state(state.clone());
    bob.bootstrap().await;
    let res = bob.register("bob@example.com", PASSWORD, "Bob").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    sqlx::query(
        "UPDATE users SET email_verified_at = now(), registration_pending = false, locale = 'en' \
         WHERE email = 'bob@example.com'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = bob.login("bob@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // The sign-up's confirmation mail goes out in the background: counted
    // once it is out, not while it may still be on its way.
    let before = common::settled_mails(&mailer).await.len();
    let res = request(&mut bob).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body["mail"], true);
    // `built` runs the export here, which spawns its mail before it ends.
    assert_eq!(built(&state, uuid(bob.user_id())).await, "ready");
    let sent = common::settled_mails(&mailer).await;
    assert_eq!(sent.len(), before + 1, "{sent:?}");
    let last = sent.last().unwrap();
    assert_eq!(last.to, "bob@example.com");
    assert_eq!(last.subject, "Your Gelabber data export is ready");
    assert!(
        last.body
            .contains("\n\nhttps://chat.example.org/settings/security\n\n"),
        "{}",
        last.body
    );
}

/// GEL-811: the archive is uploaded, then the database fails: the archive
/// must not stay in storage with nothing that knows it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_archive_whose_export_was_never_finished_is_deleted(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    request(&mut ada).await;
    // Sequences keep their value when the transaction fails, so one tells
    // the archive was uploaded and the update reached.
    sqlx::raw_sql(
        "CREATE SEQUENCE refused; \
         CREATE FUNCTION refuse_ready() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN PERFORM nextval('refused'); RAISE EXCEPTION 'the database fails'; END $$; \
         CREATE TRIGGER refuse_ready BEFORE UPDATE ON account_exports \
         FOR EACH ROW WHEN (NEW.state = 'ready') EXECUTE FUNCTION refuse_ready();",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(export::run_once(&state).await.unwrap());
    let refused: bool = sqlx::query_scalar("SELECT is_called FROM refused")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(refused, "the attempt never got to finish the export");

    let queued: Vec<String> = sqlx::query_scalar("SELECT object_key FROM storage_cleanup")
        .fetch_all(&pool)
        .await
        .unwrap();
    let [key] = &queued[..] else {
        panic!("one archive to clean up: {queued:?}");
    };
    assert!(key.starts_with(&format!("exports/{ada_id}/")), "{key}");
    assert!(state.store.head(key).await.is_ok(), "{key} was uploaded");
    sqlx::query("UPDATE storage_cleanup SET next_attempt = now(), retain_until = now()")
        .execute(&pool)
        .await
        .unwrap();
    cleanup::delete_pending(&state, 10).await.unwrap();
    assert!(state.store.head(key).await.is_err(), "{key} is still there");

    // The next attempt ends well, and nothing deletes its archive.
    sqlx::raw_sql(
        "DROP TRIGGER refuse_ready ON account_exports; \
         UPDATE account_exports SET claimed_until = now() - interval '1 second';",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(built(&state, ada_id).await, "ready");
    let queued: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(queued, 0);
    download(&mut ada).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_under_deletion_is_not_built(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    // Hold the purge's lock on the account, so the row stays while the
    // test looks at it; the account is marked as phase one marks it, with
    // the export row kept.
    let mut purge_lock = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(hashtext('account-purge'), hashtext($1::text))")
        .bind(ada_id)
        .execute(&mut *purge_lock)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(!export::run_once(&state).await.unwrap());
    let current: String =
        sqlx::query_scalar("SELECT state FROM account_exports WHERE user_id = $1")
            .bind(ada_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(current, "pending");
    sqlx::query("SELECT pg_advisory_unlock(hashtext('account-purge'), hashtext($1::text))")
        .bind(ada_id)
        .execute(&mut *purge_lock)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_export_claimed_too_often_fails(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    request(&mut ada).await;
    // Three claims ran out without a result (a process died each time).
    sqlx::query("UPDATE account_exports SET state = 'running', attempts = $1")
        .bind(export::ATTEMPTS)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE account_exports SET claimed_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(built(&state, ada_id).await, "failed");
    let view = status(&mut ada).await;
    assert_eq!(view["export"]["state"], "failed", "{view}");
    assert_eq!(view["export"]["failure"], "internal", "{view}");
    assert!(view["export"]["finished_at"].is_string());
    let res = request(&mut ada).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
}

/// A feedback entry of `user` written straight to the table, with an image
/// under `key` when given.
async fn feedback_entry(pool: &PgPool, user: Uuid, text: &str, image: Option<(&str, i32)>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO feedback (kind, user_id, client, os, app_version, locale, page, body, \
             image_key, image_type, image_bytes, created_at) \
         VALUES ('problem', $1, 'desktop', 'windows', '0.10.0', 'en', '/settings/appearance', \
             $2, $3, CASE WHEN $3 IS NOT NULL THEN 'image/png' END, $4, clock_timestamp()) \
         RETURNING id",
    )
    .bind(user)
    .bind(text)
    .bind(image.map(|(key, _)| key))
    .bind(image.map(|(_, size)| size))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_persons_feedback_with_its_replies(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let lena = signed_up(&state, "lena@example.com", "Lena").await;
    let ada_id = uuid(ada.user_id());
    let lena_id = uuid(lena.user_id());

    let key = format!("feedback/{ada_id}/{}", Uuid::new_v4());
    state
        .store
        .put(&key, "image/png", PNG.to_vec())
        .await
        .unwrap();
    let with_image = feedback_entry(&pool, ada_id, "Es hakt", Some((&key, PNG.len() as i32))).await;
    let plain = feedback_entry(&pool, ada_id, "Toll", None).await;
    sqlx::query("UPDATE feedback SET diagnostics = '{\"samples\": []}' WHERE id = $1")
        .bind(plain)
        .execute(&pool)
        .await
        .unwrap();
    feedback_entry(&pool, lena_id, "Not Ada's", None).await;
    for (author_kind, author, text) in [
        ("operator", lena_id, "Danke, schauen wir uns an"),
        ("person", ada_id, "Gerne"),
    ] {
        sqlx::query(
            "INSERT INTO feedback_messages (feedback_id, author_kind, author_id, body, created_at) \
             VALUES ($1, $2, $3, $4, clock_timestamp())",
        )
        .bind(with_image)
        .bind(author_kind)
        .bind(author)
        .bind(text)
        .execute(&pool)
        .await
        .unwrap();
    }

    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    assert_eq!(entries[&format!("feedback/{with_image}.png")], PNG);
    let readme = String::from_utf8(entries["README.txt"].clone()).unwrap();
    assert!(
        readme.contains("feedback.json") && readme.contains(" feedback/"),
        "{readme}"
    );
    let feedback = json_entry(&entries, "feedback.json");
    assert_eq!(
        feedback,
        json!([
            {
                "id": with_image,
                "kind": "problem",
                "status": "open",
                "created_at": feedback[0]["created_at"],
                "text": "Es hakt",
                "context": {
                    "client": "desktop",
                    "os": "windows",
                    "app_version": "0.10.0",
                    "locale": "en",
                    "page": "/settings/appearance",
                },
                "image": format!("feedback/{with_image}.png"),
                "diagnostics": null,
                "messages": [
                    {
                        "from": "operators",
                        "text": "Danke, schauen wir uns an",
                        "created_at": feedback[0]["messages"][0]["created_at"],
                    },
                    {
                        "from": "you",
                        "text": "Gerne",
                        "created_at": feedback[0]["messages"][1]["created_at"],
                    },
                ],
            },
            {
                "id": plain,
                "kind": "problem",
                "status": "open",
                "created_at": feedback[1]["created_at"],
                "text": "Toll",
                "context": {
                    "client": "desktop",
                    "os": "windows",
                    "app_version": "0.10.0",
                    "locale": "en",
                    "page": "/settings/appearance",
                },
                "image": null,
                "diagnostics": { "samples": [] },
                "messages": [],
            },
        ])
    );
    assert!(!feedback.to_string().contains("Lena"));
}

/// Feedback images count toward the size check before the build.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn feedback_images_count_toward_the_size_limit(pool: PgPool) {
    let mut state = without_worker(pool.clone());
    state.export_max_bytes = 100_000;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    let key = format!("feedback/{ada_id}/{}", Uuid::new_v4());
    feedback_entry(&pool, ada_id, "Groß", Some((&key, 100_001))).await;
    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "failed");
    assert_eq!(attempts(&pool).await, 1);
}

/// GEL-21: a message edited for oneself under a block is exported as its
/// author reads it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_an_edit_kept_for_oneself(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let bob_id = uuid(bob.user_id());
    ada.befriend(bob.user_id()).await;
    let res = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let dm = id_of(&res.body);
    let sent = post(&mut bob, &dm, json!({ "content": "alter text" })).await;
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", bob.user_id()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let edited = bob
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", id_of(&sent)),
            Some(json!({ "content": "neuer text" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);

    let res = request(&mut bob).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(built(&state, bob_id).await, "ready");
    let entries = download(&mut bob).await;
    let messages = json_entry(&entries, &format!("messages/dms/{dm}.json"))["messages"].clone();
    assert_eq!(messages[0]["content"], "neuer text", "{messages}");
    assert_eq!(
        messages[0]["edited_at"], edited.body["edited_at"],
        "{messages}"
    );
}

/// The official messages the operators sent the person (GEL-191) are part
/// of the archive, oldest first, without who sent them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_operators_messages_to_the_person(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let lena = signed_up(&state, "lena@example.com", "Lena").await;
    let ada_id = uuid(ada.user_id());
    let lena_id = uuid(lena.user_id());
    for (to, content, read) in [
        (ada_id, "Willkommen", true),
        (ada_id, "**Wartung** heute", false),
        (lena_id, "Not Ada's", false),
    ] {
        sqlx::query(
            "INSERT INTO operator_messages (user_id, content, sent_by, sent_by_email, created_at, \
                 read_at) \
             VALUES ($1, $2, $3, 'lena@example.com', clock_timestamp(), \
                 CASE WHEN $4 THEN clock_timestamp() END)",
        )
        .bind(to)
        .bind(content)
        .bind(lena_id)
        .bind(read)
        .execute(&pool)
        .await
        .unwrap();
    }

    request(&mut ada).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    let readme = String::from_utf8(entries["README.txt"].clone()).unwrap();
    assert!(readme.contains("operator_messages.json"), "{readme}");
    let messages = json_entry(&entries, "operator_messages.json")["messages"].clone();
    assert_eq!(
        messages,
        json!([
            {
                "content": "Willkommen",
                "created_at": messages[0]["created_at"],
                "read_at": messages[0]["read_at"],
            },
            {
                "content": "**Wartung** heute",
                "created_at": messages[1]["created_at"],
                "read_at": null,
            },
        ])
    );
    assert!(messages[0]["read_at"].is_string(), "{messages}");
    assert!(
        !String::from_utf8_lossy(&entries["operator_messages.json"]).contains("lena"),
        "{messages}"
    );
}

/// Messages that wait for their time are the person's too (GEL-96).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn scheduled_messages_and_their_files_are_in_the_archive(pool: PgPool) {
    let mut state = common::state(pool);
    state.workers.account_export = None;
    state.workers.storage_cleanup = None;
    state.workers.scheduled_messages = None;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = uuid(ada.user_id());
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    let channel_id = res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .map(id_of)
        .unwrap();
    let signed = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({ "filename": "plan.txt", "content_type": "text/plain", "size": 4 })),
        )
        .await;
    let file_id = id_of(&signed.body);
    ada.store
        .put(&format!("att/{file_id}"), "text/plain", b"Plan".to_vec())
        .await
        .unwrap();
    let res = ada
        .send(
            Method::POST,
            "/api/me/scheduled",
            Some(json!({
                "channel_id": channel_id,
                "content": "Morgen früh",
                "attachment_ids": [file_id],
                "send_at": chrono::Utc::now() + chrono::TimeDelta::days(1),
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    assert_eq!(request(&mut ada).await.status, StatusCode::ACCEPTED);
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    let message = json_entry(&entries, "scheduled_messages.json")["messages"][0].clone();
    assert_eq!(message["content"], "Morgen früh");
    assert_eq!(message["target"]["server_name"], "Team");
    let path = format!("files/{file_id}/plan.txt");
    assert_eq!(message["attachments"][0]["path"], path.as_str());
    assert_eq!(message["attachments"][0]["voice"], Value::Null);
    assert_eq!(entries[&path], b"Plan");
}

/// What the person drew on whiteboards, theirs alone and without what they
/// removed (GEL-284).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_what_the_person_drew(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let team = json!({ "name": "Team" });
    let res = ada.send(Method::POST, "/api/servers", Some(team)).await;
    let server = id_of(&res.body);
    let note = json!({ "color": "red", "x": 1, "y": 2, "text": "Hallo" });
    let shape = json!({ "kind": "note", "data": note });
    let [kept, removed] = [Uuid::new_v4(), Uuid::new_v4()];
    let element = |id: Uuid| format!("/api/servers/{server}/whiteboard/elements/{id}");
    for id in [kept, removed] {
        let res = ada
            .send(Method::PUT, &element(id), Some(shape.clone()))
            .await;
        assert!(res.status.is_success(), "{}", res.body);
    }
    ada.send(Method::DELETE, &element(removed), None).await;

    for client in [&mut ada, &mut bob] {
        request_parts(client, json!({ "messages": true })).await;
        assert_eq!(built(&state, uuid(client.user_id())).await, "ready");
    }
    let drawn = json_entry(&download(&mut ada).await, "whiteboard.json");
    assert_eq!(drawn.as_array().unwrap().len(), 1, "{drawn}");
    assert_eq!(drawn[0]["id"], kept.to_string());
    assert_eq!(drawn[0]["server_id"], server.as_str());
    assert_eq!(drawn[0]["server_name"], "Team");
    assert_eq!(drawn[0]["kind"], "note");
    assert_eq!(drawn[0]["data"], note);
    assert!(drawn[0]["created_at"].is_string());
    assert!(!download(&mut bob).await.contains_key("whiteboard.json"));
}

/// GEL-282: the DMs the person pinned or closed in their list, with when,
/// and nothing of the peer's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_pinned_and_closed_dms_and_missed_calls(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_up(&state, "cara@example.com", "Cara").await;
    ada.befriend(bob.user_id()).await;
    ada.befriend(cara.user_id()).await;
    let mut ids = Vec::new();
    for peer in [bob.user_id(), cara.user_id()] {
        let res = ada
            .send(Method::POST, "/api/dms", Some(json!({ "user_id": peer })))
            .await;
        assert!(res.status.is_success(), "{}", res.body);
        ids.push(id_of(&res.body));
    }
    let [with_bob, with_cara] = <[String; 2]>::try_from(ids).unwrap();
    for (method, path) in [
        (Method::PUT, format!("/api/dms/{with_bob}/pin")),
        (Method::POST, format!("/api/dms/{with_cara}/close")),
    ] {
        let res = ada.send(method, &path, None).await;
        assert!(res.status.is_success(), "{}", res.body);
    }
    // Bob's pin is his own.
    let res = bob
        .send(Method::PUT, &format!("/api/dms/{with_bob}/pin"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);

    request_parts(&mut ada, json!({ "messages": true })).await;
    assert_eq!(built(&state, uuid(ada.user_id())).await, "ready");
    let entries = download(&mut ada).await;
    let rows = json_entry(&entries, "dm_list.json");
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let row = |channel: &str| rows.iter().find(|r| r["channel_id"] == channel).unwrap();
    assert!(row(&with_bob)["pinned_at"].is_string());
    assert!(row(&with_bob)["closed_at"].is_null());
    assert!(row(&with_cara)["closed_at"].is_string());
    assert!(row(&with_cara)["pinned_at"].is_null());

    // A call of Bob's that Ada missed names her (GEL-322).
    assert!(!entries.contains_key("missed_calls.json"));
    let by = json!({ "id": bob.user_id(), "name": "Bob" });
    let missed = json!({ "by": by, "seconds": null, "missed": [ada.user_id()] });
    sqlx::query(
        "INSERT INTO messages (channel_id, author_id, content, system) \
         VALUES ($1, $2, 'Verpasster Anruf von Bob', $3)",
    )
    .bind(uuid(&with_bob))
    .bind(uuid(bob.user_id()))
    .bind(json!({ "kind": "call", "params": missed }))
    .execute(&state.db)
    .await
    .unwrap();
    sqlx::query("DELETE FROM account_exports")
        .execute(&state.db)
        .await
        .unwrap();
    request_parts(&mut ada, json!({ "messages": true })).await;
    assert_eq!(built(&state, uuid(ada.user_id())).await, "ready");
    let calls = json_entry(&download(&mut ada).await, "missed_calls.json");
    assert_eq!(calls[0]["channel_id"], with_bob.as_str());
    assert_eq!(calls[0]["by"], by);
    assert!(calls[0]["ended_at"].is_string());

    // Without any, no file.
    request_parts(&mut cara, json!({ "messages": true })).await;
    assert_eq!(built(&state, uuid(cara.user_id())).await, "ready");
    assert!(!download(&mut cara).await.contains_key("dm_list.json"));
}

/// GEL-146, GEL-150: `join_requests.json` has the person's own requests to
/// join a server: those that wait with their text, the decided ones without
/// who decided; without any there is no file.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_join_requests(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut lena = signed_up(&state, "lena@example.com", "Lena").await;
    let server = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Modellbau-Keller" })),
        )
        .await;
    let server = id_of(&server.body);
    sqlx::query(
        "INSERT INTO server_join_decisions (server_id, user_id, decision, decided_by) \
         VALUES ($1, $2, 'declined', $3)",
    )
    .bind(uuid(&server))
    .bind(uuid(lena.user_id()))
    .bind(uuid(ada.user_id()))
    .execute(&pool)
    .await
    .unwrap();
    // Declined back then, asked again since.
    sqlx::query(
        "INSERT INTO server_join_requests (server_id, user_id, message) \
         VALUES ($1, $2, 'Ich baue Schiffe.')",
    )
    .bind(uuid(&server))
    .bind(uuid(lena.user_id()))
    .execute(&pool)
    .await
    .unwrap();

    for (person, any) in [(&mut lena, true), (&mut ada, false)] {
        request_parts(person, json!({ "account": true })).await;
        assert_eq!(built(&state, uuid(person.user_id())).await, "ready");
        let entries = download(person).await;
        assert_eq!(entries.contains_key("join_requests.json"), any);
        if any {
            let rows = json_entry(&entries, "join_requests.json");
            assert_eq!(
                rows,
                json!([{
                    "server_id": server,
                    "server_name": "Modellbau-Keller",
                    "message": "Ich baue Schiffe.",
                    "created_at": rows[0]["created_at"],
                }, {
                    "server_id": server,
                    "server_name": "Modellbau-Keller",
                    "decision": "declined",
                    "decided_at": rows[1]["decided_at"],
                }])
            );
        }
    }
}

/// GEL-311: a group's file names the group and its members next to the
/// person's messages; who left it learns neither any more.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_names_a_group_and_its_members_to_a_member(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let cara = signed_up(&state, "cara@example.com", "Cara").await;
    ada.befriend(bob.user_id()).await;
    ada.befriend(cara.user_id()).await;
    let created = ada
        .send(
            Method::POST,
            "/api/dms/groups",
            Some(json!({ "user_ids": [bob.user_id(), cara.user_id()], "name": "Kino" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let group = id_of(&created.body);
    let asked = id_of(&post(&mut ada, &group, json!({ "content": "Heute?" })).await);
    post(&mut ada, &group, json!({ "forward_of": asked })).await;
    post(&mut bob, &group, json!({ "content": "Gern" })).await;
    let left = bob
        .send(
            Method::DELETE,
            &format!("/api/dms/{group}/members/me"),
            None,
        )
        .await;
    assert_eq!(left.status, StatusCode::NO_CONTENT, "{}", left.body);

    request(&mut ada).await;
    assert_eq!(built(&state, uuid(ada.user_id())).await, "ready");
    let file = json_entry(
        &download(&mut ada).await,
        &format!("messages/dms/{group}.json"),
    );
    assert_eq!(file["channel"]["kind"], "group");
    assert_eq!(file["channel"]["name"], "Kino");
    let mut members: Vec<&str> = file["channel"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["name"].as_str().unwrap())
        .collect();
    members.sort_unstable();
    assert_eq!(members, ["Ada", "Cara"]);
    assert_eq!(file["messages"].as_array().unwrap().len(), 2, "{file}");
    // Where the original is, as the API tells a client (GEL-710).
    assert_eq!(
        file["messages"][1]["forward"]["origin"],
        json!({ "channel_id": group, "message_id": asked }),
        "{file}"
    );

    request(&mut bob).await;
    assert_eq!(built(&state, uuid(bob.user_id())).await, "ready");
    let file = json_entry(
        &download(&mut bob).await,
        &format!("messages/dms/{group}.json"),
    );
    assert!(file["channel"]["name"].is_null(), "{file}");
    assert_eq!(file["channel"]["members"], json!([]));
    assert_eq!(file["messages"][0]["content"], "Gern");
}

/// GEL-707: every group the person is a member of has its file with the
/// name and members, also one they never wrote in or only pinned; a group
/// they left is not one of theirs any more. (A group cannot be closed.)
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_lists_the_groups_the_person_never_wrote_in(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_up(&state, "cara@example.com", "Cara").await;
    let mut dave = signed_up(&state, "dave@example.com", "Dave").await;
    for friend in [bob.user_id(), cara.user_id(), dave.user_id()] {
        ada.befriend(friend).await;
    }
    let user_ids = [bob.user_id(), cara.user_id(), dave.user_id()];
    let created = ada
        .send(
            Method::POST,
            "/api/dms/groups",
            Some(json!({ "user_ids": user_ids, "name": "Kino" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let group = id_of(&created.body);
    for (client, method, path) in [
        (&mut bob, Method::PUT, format!("/api/dms/{group}/pin")),
        (
            &mut dave,
            Method::DELETE,
            format!("/api/dms/{group}/members/me"),
        ),
    ] {
        let res = client.send(method, &path, None).await;
        assert!(res.status.is_success(), "{}", res.body);
    }

    // Ada created it, Bob pinned it, Cara did nothing; none of them wrote.
    for client in [&mut ada, &mut bob, &mut cara] {
        request_parts(client, json!({ "messages": true })).await;
        assert_eq!(built(&state, uuid(client.user_id())).await, "ready");
        let file = json_entry(
            &download(client).await,
            &format!("messages/dms/{group}.json"),
        );
        assert_eq!(file["channel"]["kind"], "group");
        assert_eq!(file["channel"]["name"], "Kino");
        let members = file["channel"]["members"].as_array().unwrap();
        let mut names: Vec<&str> = members
            .iter()
            .map(|member| member["name"].as_str().unwrap())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["Ada", "Bob", "Cara"]);
        let me = members
            .iter()
            .find(|member| member["id"] == client.user_id())
            .unwrap();
        assert!(me["joined_at"].is_string(), "{file}");
        assert_eq!(file["messages"], json!([]));
    }

    // Dave left: only the line that says so, no name and no members.
    request_parts(&mut dave, json!({ "messages": true })).await;
    assert_eq!(built(&state, uuid(dave.user_id())).await, "ready");
    let file = json_entry(
        &download(&mut dave).await,
        &format!("messages/dms/{group}.json"),
    );
    assert!(file["channel"]["name"].is_null(), "{file}");
    assert_eq!(file["channel"]["members"], json!([]));
    assert_eq!(file["messages"].as_array().unwrap().len(), 1, "{file}");
}

/// GEL-280: `events.json` has the events the person planned and those they
/// are going to; without any there is no file.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_events(pool: PgPool) {
    let state = without_worker(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut lena = signed_up(&state, "lena@example.com", "Lena").await;
    let server = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Modellbau-Keller" })),
        )
        .await;
    let server = id_of(&server.body);
    let voice = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({ "name": "Werkbank", "kind": "voice" })),
        )
        .await;
    let event = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/events"),
            Some(json!({
                "title": "Basteln",
                "channel_id": id_of(&voice.body),
                "starts_at": chrono::Utc::now() + chrono::TimeDelta::hours(1),
            })),
        )
        .await;
    assert_eq!(event.status, StatusCode::CREATED, "{}", event.body);
    let event = id_of(&event.body);
    let going = ada
        .send(Method::PUT, &format!("/api/events/{event}/going"), None)
        .await;
    assert_eq!(going.status, StatusCode::OK, "{}", going.body);

    request_parts(&mut ada, json!({ "account": true })).await;
    assert_eq!(built(&state, uuid(ada.user_id())).await, "ready");
    let events = json_entry(&download(&mut ada).await, "events.json");
    assert_eq!(events["created"][0]["id"], event.as_str());
    assert_eq!(events["created"][0]["server_name"], "Modellbau-Keller");
    assert_eq!(events["going"][0]["title"], "Basteln");
    assert!(events["going"][0]["marked_at"].is_string());

    request_parts(&mut lena, json!({ "account": true })).await;
    assert_eq!(built(&state, uuid(lena.user_id())).await, "ready");
    assert!(!download(&mut lena).await.contains_key("events.json"));
}

/// GEL-272: a post's title is what its author wrote, so it is there also
/// when they deleted the post's first message.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_archive_holds_the_opened_and_the_followed_posts(pool: PgPool) {
    let state = without_worker(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    let server = id_of(&res.body);
    let mut create = async |path: String, body: Value| {
        let res = ada.send(Method::POST, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{path}: {}", res.body);
        res.body
    };
    let forum = json!({ "name": "hilfe", "kind": "forum" });
    let forum = id_of(&create(format!("/api/servers/{server}/channels"), forum).await);
    let body = json!({ "title": "Drucker klemmt", "content": "Papierstau" });
    let post = create(format!("/api/channels/{forum}/posts"), body).await;
    let first = post["first_message_id"].as_str().unwrap();
    let post = id_of(&post);
    let res = ada
        .send(Method::DELETE, &format!("/api/messages/{first}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);

    assert_eq!(request(&mut ada).await.status, StatusCode::ACCEPTED);
    assert_eq!(built(&state, uuid(ada.user_id())).await, "ready");
    let entries = download(&mut ada).await;
    let file = json_entry(&entries, &format!("messages/servers/{server}/{post}.json"));
    let about = &file["channel"];
    assert_eq!(about["name"], "Drucker klemmt", "{file}");
    assert_eq!(about["forum"], json!({ "id": forum, "name": "hilfe" }));
    assert!(about["opened_at"].is_string(), "{file}");
    assert_eq!(
        json_entry(&entries, "followed_posts.json"),
        json!([{ "post_id": post, "forum_id": forum, "server_id": server, "following": true }])
    );
}
