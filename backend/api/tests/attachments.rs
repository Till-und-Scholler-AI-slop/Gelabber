//! Presign, type/size limits, bind-to-message, and auth-gated download
//! (issue #7). Bytes go through the in-memory store — no live MinIO.

use crate::common;

use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;

async fn two_users(pool: PgPool) -> (Client, Client) {
    two_users_in(common::state(pool)).await
}

async fn two_users_in(shared: gelabber_api::AppState) -> (Client, Client) {
    let mut owner = Client::from_state(shared.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mut member = Client::from_state(shared);
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    (owner, member)
}

async fn create_server(client: &mut Client, name: &str) -> Value {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn server_with_member(owner: &mut Client, member: &mut Client) -> Value {
    let server = create_server(owner, "Team").await;
    let id = server["id"].as_str().unwrap();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let res = member
        .send(
            Method::POST,
            &format!(
                "/api/invites/{}/join",
                invite.body["code"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    server
}

fn text_channel_id(server: &Value) -> String {
    server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .expect("text channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn presign_ok(
    client: &mut Client,
    channel_id: &str,
    filename: &str,
    content_type: &str,
    size: i64,
) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": filename,
                "content_type": content_type,
                "size": size,
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// Smallest bytes that pass the content check for `image/png`.
/// A PNG header declaring 64×64; the rest is never decoded.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";

async fn put_object(client: &Client, attachment_id: &str, content_type: &str, bytes: &[u8]) {
    let key = format!("att/{attachment_id}");
    client
        .store
        .put(&key, content_type, bytes.to_vec())
        .await
        .expect("put");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn presign_requires_session_and_membership(pool: PgPool) {
    let mut anon = Client::new(pool.clone());
    anon.bootstrap().await;
    let id = "00000000-0000-0000-0000-000000000001";
    let res = anon
        .send(
            Method::POST,
            &format!("/api/channels/{id}/attachments"),
            Some(json!({
                "filename": "a.png",
                "content_type": "image/png",
                "size": 12,
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);

    let (mut owner, mut stranger) = two_users(pool).await;
    let server = create_server(&mut owner, "Secret").await;
    let channel_id = text_channel_id(&server);
    let denied = stranger
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": "a.png",
                "content_type": "image/png",
                "size": 12,
            })),
        )
        .await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn name_and_size_are_enforced(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);

    let huge = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": "big.png",
                "content_type": "image/png",
                "size": 25 * 1024 * 1024 + 1,
            })),
        )
        .await;
    assert_eq!(huge.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(huge.body["fields"]["size"], "too_long");

    let empty = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": "",
                "content_type": "image/png",
                "size": 0,
            })),
        )
        .await;
    assert_eq!(empty.body["fields"]["filename"], "required");
    assert_eq!(empty.body["fields"]["size"], "required");
}

/// GEL-614: the operator raises the largest file. A 90 MB file goes up,
/// joins a message and comes down whole; the clients read both limits
/// from the upload quota, and a file over the setting is still refused.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_operator_sets_the_largest_file(pool: PgPool) {
    const MIB: i64 = 1024 * 1024;
    let state = common::state_with(pool, &[("API_ATTACHMENT_MAX_MB", "100")]);
    let (mut owner, mut member) = two_users_in(state).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);

    let quota = owner.send(Method::GET, "/api/me/upload-quota", None).await;
    assert_eq!(quota.status, StatusCode::OK, "{}", quota.body);
    assert_eq!(quota.body["file_max"], 100 * MIB, "{}", quota.body);
    assert_eq!(quota.body["message_max"], 100 * MIB, "{}", quota.body);

    let over = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": "big.zip",
                "content_type": "application/zip",
                "size": 100 * MIB + 1,
            })),
        )
        .await;
    assert_eq!(over.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(over.body["fields"]["size"], "too_long");

    let mut zip = b"PK\x03\x04".to_vec();
    zip.resize(90 * MIB as usize, 7);
    let id = upload(&mut owner, &channel_id, "big.zip", "application/zip", &zip).await;
    let (status, body) = post_files(&mut owner, &channel_id, std::slice::from_ref(&id)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["attachments"][0]["size"], 90 * MIB, "{body}");
    let (status, _, bytes) = member
        .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes == zip, "the download differs from the upload");
}

/// Without the setting the limits stay as they were: 25 MiB a file and
/// 100 MiB a message, as the upload quota tells the clients.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_the_setting_the_limits_stay(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let quota = owner.send(Method::GET, "/api/me/upload-quota", None).await;
    assert_eq!(quota.status, StatusCode::OK, "{}", quota.body);
    assert_eq!(quota.body["file_max"], 25 * 1024 * 1024, "{}", quota.body);
    assert_eq!(
        quota.body["message_max"],
        100 * 1024 * 1024,
        "{}",
        quota.body
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn send_files_is_required_to_presign_and_attach(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);

    let stripped = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "join_voice"] })),
        )
        .await;
    assert_eq!(stripped.status, StatusCode::OK, "{}", stripped.body);

    let denied = member
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": "a.png",
                "content_type": "image/png",
                "size": 4,
            })),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.body["error"], "forbidden");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn message_carries_attachment_after_upload(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let png = PNG;

    let signed = presign_ok(
        &mut owner,
        &channel_id,
        "cat.png",
        "image/png",
        png.len() as i64,
    )
    .await;
    // The memory store has no URL of its own: uploads go through the API.
    assert_eq!(
        signed["upload_url"],
        format!("/api/attachments/{}/upload", signed["id"].as_str().unwrap())
    );
    assert_eq!(signed["headers"]["Content-Type"], "image/png");
    assert_eq!(signed["headers"]["Content-Length"], png.len().to_string());
    assert_eq!(signed["attachment"]["filename"], "cat.png");
    let attachment_id = signed["id"].as_str().unwrap().to_owned();

    // Claiming the id without putting the object is rejected.
    let missing = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({
                "content": "look",
                "attachment_ids": [attachment_id],
            })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.body["fields"]["attachment_ids"], "invalid");

    put_object(&owner, &attachment_id, "image/png", png).await;

    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({
                "content": "look",
                "attachment_ids": [attachment_id],
            })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    assert_eq!(posted.body["content"], "look");
    assert_eq!(posted.body["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(posted.body["attachments"][0]["id"], attachment_id);
    assert_eq!(posted.body["attachments"][0]["filename"], "cat.png");
    assert_eq!(posted.body["attachments"][0]["size"], png.len());

    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(
        page.body["messages"][0]["attachments"][0]["id"],
        attachment_id
    );

    let (status, headers, bytes) = owner
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(bytes, png);

    // Re-binding the same upload is invalid.
    let reuse = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({
                "content": "again",
                "attachment_ids": [attachment_id],
            })),
        )
        .await;
    assert_eq!(reuse.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn attachment_only_message_and_file_only_edit(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let png = PNG;
    let signed = presign_ok(
        &mut owner,
        &channel_id,
        "a.png",
        "image/png",
        PNG.len() as i64,
    )
    .await;
    let attachment_id = signed["id"].as_str().unwrap();
    put_object(&owner, attachment_id, "image/png", png).await;

    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({
                "content": "   ",
                "attachment_ids": [attachment_id],
            })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    assert_eq!(posted.body["content"], "");
    assert_eq!(posted.body["attachments"].as_array().unwrap().len(), 1);

    let edited = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", posted.body["id"].as_str().unwrap()),
            Some(json!({ "content": "" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["attachments"][0]["filename"], "a.png");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn jpeg_png_and_webp_bind_for_the_other_member(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    use gelabber_api::image_size::fixtures;
    let (jpeg, webp) = (fixtures::jpeg(64, 64), fixtures::webp(64, 64));
    let images: &[(&str, &str, &[u8])] = &[
        ("cat.jpg", "image/jpeg", &jpeg),
        ("cat.png", "image/png", PNG),
        ("cat.webp", "image/webp", &webp),
    ];
    for (filename, content_type, bytes) in images {
        let signed = presign_ok(
            &mut owner,
            &channel_id,
            filename,
            content_type,
            bytes.len() as i64,
        )
        .await;
        let attachment_id = signed["id"].as_str().unwrap();
        put_object(&owner, attachment_id, content_type, bytes).await;
        let posted = owner
            .send(
                Method::POST,
                &format!("/api/channels/{channel_id}/messages"),
                Some(json!({
                    "content": filename,
                    "attachment_ids": [attachment_id],
                })),
            )
            .await;
        assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
        assert_eq!(posted.body["attachments"][0]["content_type"], *content_type);
        assert_eq!(posted.body["attachments"][0]["size"], bytes.len());

        let (status, headers, body) = member
            .send_raw(
                Method::GET,
                &format!("/api/attachments/{attachment_id}"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], *content_type);
        assert_eq!(body, *bytes);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn mismatched_upload_is_dropped_and_not_referenced(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let signed = presign_ok(&mut owner, &channel_id, "cat.jpg", "image/jpeg", 8).await;
    let attachment_id = signed["id"].as_str().unwrap();
    // Declared 8 bytes, stored 3: truncated upload must not become a message.
    put_object(&owner, attachment_id, "image/jpeg", &[1, 2, 3]).await;

    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({
                "content": "look",
                "attachment_ids": [attachment_id],
            })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(posted.body["fields"]["size"], "invalid");

    let page = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body["messages"].as_array().unwrap().is_empty());

    let (owner_status, _, _) = owner
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(owner_status, StatusCode::NOT_FOUND);
    let (member_status, _, _) = member
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(member_status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cannot_steal_someone_elses_upload(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let signed = presign_ok(&mut owner, &channel_id, "secret.png", "image/png", 3).await;
    let attachment_id = signed["id"].as_str().unwrap();
    put_object(&owner, attachment_id, "image/png", &[9, 8, 7]).await;

    let stolen = member
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({
                "content": "mine",
                "attachment_ids": [attachment_id],
            })),
        )
        .await;
    assert_eq!(stolen.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(stolen.body["fields"]["attachment_ids"], "invalid");

    let (status, _, _) = member
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// `?download=1` saves the file instead of showing it (#201 review): the
/// picture link stays `inline`, the variant says `attachment`, with the exact
/// name as `filename*` and a quote-free ASCII fallback.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn download_variant_asks_to_save_the_file(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let png = PNG;
    let name = "Bär \"1\".png";
    let signed = presign_ok(&mut owner, &channel_id, name, "image/png", PNG.len() as i64).await;
    let attachment_id = signed["id"].as_str().unwrap();
    put_object(&owner, attachment_id, "image/png", png).await;
    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "", "attachment_ids": [attachment_id] })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);

    let (status, headers, bytes) = member
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["content-disposition"],
        "inline; filename=\"B_r _1_.png\"; filename*=UTF-8''B%C3%A4r%20%221%22.png"
    );
    assert_eq!(headers["vary"], "Cookie");
    assert_eq!(bytes, png);

    let (status, headers, bytes) = member
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{attachment_id}?download=1"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"B_r _1_.png\"; filename*=UTF-8''B%C3%A4r%20%221%22.png"
    );
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(bytes, png);
}

async fn upload(
    client: &mut Client,
    channel_id: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> String {
    let signed = presign_ok(
        client,
        channel_id,
        filename,
        content_type,
        bytes.len() as i64,
    )
    .await;
    let id = signed["id"].as_str().unwrap().to_owned();
    put_object(client, &id, content_type, bytes).await;
    id
}

async fn post_files(client: &mut Client, channel_id: &str, ids: &[String]) -> (StatusCode, Value) {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "", "attachment_ids": ids })),
        )
        .await;
    (res.status, res.body)
}

/// GEL-306: a send repeated with the same nonce finds its files bound to
/// the message it already wrote; it answers with that message, not with an
/// error about the files.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_repeated_send_with_files_answers_with_the_first_message(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let ids = [upload(&mut owner, &channel_id, "a.png", "image/png", PNG).await];
    let send = json!({ "content": "", "attachment_ids": ids, "nonce": uuid::Uuid::new_v4() });
    let path = format!("/api/channels/{channel_id}/messages");

    let first = owner.send(Method::POST, &path, Some(send.clone())).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let again = owner.send(Method::POST, &path, Some(send)).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["id"], first.body["id"]);
    assert_eq!(again.body["attachments"], first.body["attachments"]);
}

/// Issue #255: several files in one message, in the order they were sent.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn three_images_and_a_pdf_in_one_message(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let mut ids = Vec::new();
    for name in ["a.png", "b.png", "c.png"] {
        ids.push(upload(&mut owner, &channel_id, name, "image/png", PNG).await);
    }
    ids.push(
        upload(
            &mut owner,
            &channel_id,
            "doc.pdf",
            "application/pdf",
            b"%PDF-1.7\n",
        )
        .await,
    );
    let (status, body) = post_files(&mut owner, &channel_id, &ids).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let names: Vec<&str> = body["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["filename"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["a.png", "b.png", "c.png", "doc.pdf"]);

    // A PDF is only ever a download, also from the display link.
    let (status, headers, _) = member
        .send_raw(Method::GET, &format!("/api/attachments/{}", ids[3]), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/pdf");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"doc.pdf\""
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn eleventh_file_and_oversized_message_are_rejected(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let eleven: Vec<String> = (0..11).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let (status, body) = post_files(&mut owner, &channel_id, &eleven).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"]["attachment_ids"], "too_long");

    // Five files of 21 MiB: each is allowed, together over 100 MiB.
    let mut big = PNG.to_vec();
    big.resize(21 * 1024 * 1024, 0);
    let mut ids = Vec::new();
    for i in 0..5 {
        ids.push(
            upload(
                &mut owner,
                &channel_id,
                &format!("{i}.png"),
                "image/png",
                &big,
            )
            .await,
        );
    }
    let (status, body) = post_files(&mut owner, &channel_id, &ids).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"]["attachment_ids"], "too_large");
    let (status, body) = post_files(&mut owner, &channel_id, &ids[..4]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn declared_type_must_match_the_bytes(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let good = upload(&mut owner, &channel_id, "ok.png", "image/png", PNG).await;
    let bad = upload(
        &mut owner,
        &channel_id,
        "cat.png",
        "image/png",
        b"MZ\x90\0not a png",
    )
    .await;
    let (status, body) = post_files(&mut owner, &channel_id, &[good, bad]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // The field names the position of the rejected file.
    assert_eq!(body["fields"]["attachment_ids.1"], "mismatch", "{body}");
    // A file that is only saved is checked as well.
    let bad = upload(&mut owner, &channel_id, "cat.avif", "image/avif", PNG).await;
    let (status, body) = post_files(&mut owner, &channel_id, &[bad]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"]["attachment_ids.0"], "mismatch", "{body}");
    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert!(page.body["messages"].as_array().unwrap().is_empty());
}

/// A small file can declare a canvas every viewer's browser would have to
/// decode: past 16384 px a side or 64 megapixels it is refused at bind.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_image_too_large_to_decode_is_refused(pool: PgPool) {
    use gelabber_api::image_size::fixtures;
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    // The frame header behind 2 KiB of EXIF, past the usual 512-byte prefix.
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1, 0x08, 0x02];
    jpeg.resize(4 + 0x0802, 0);
    jpeg.extend_from_slice(&fixtures::jpeg(16000, 16000)[8..]);
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&20000u16.to_le_bytes());
    gif.extend_from_slice(&10u16.to_le_bytes());
    gif.extend_from_slice(&[0, 0, 0, b';']);
    // GEL-45: the size behind more than the content check reads. Five
    // 64 KiB comments push a JPEG's frame header past its 256 KiB prefix,
    // and a 6 KiB comment extension a GIF's first frame past its 4 KiB.
    let mut late_jpeg = vec![0xff, 0xd8];
    for _ in 0..5 {
        late_jpeg.extend_from_slice(&[0xff, 0xfe, 0xff, 0xff]);
        late_jpeg.resize(late_jpeg.len() + 0xfffd, b'x');
    }
    late_jpeg.extend_from_slice(&fixtures::jpeg(30000, 30000)[8..]);
    let late_gif = gif_with_late_frame(20000, 20000);
    let refused: [(&str, &str, Vec<u8>); 7] = [
        ("wide.png", "image/png", fixtures::png(16385, 1)),
        ("area.png", "image/png", fixtures::png(9000, 9000)),
        ("big.webp", "image/webp", fixtures::webp(16383, 16383)),
        ("exif.jpg", "image/jpeg", jpeg),
        ("wide.gif", "image/gif", gif),
        ("comments.jpg", "image/jpeg", late_jpeg.clone()),
        ("comments.gif", "image/gif", late_gif),
    ];
    for (name, content_type, bytes) in refused {
        let ok = upload(&mut owner, &channel_id, "ok.png", "image/png", PNG).await;
        let big = upload(&mut owner, &channel_id, name, content_type, &bytes).await;
        let (status, body) = post_files(&mut owner, &channel_id, &[ok, big.clone()]).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
        assert_eq!(
            body["fields"]["attachment_ids.1"], "too_long",
            "{name}: {body}"
        );
        // Refused again on the next try, alone.
        let (status, body) = post_files(&mut owner, &channel_id, &[big]).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
        assert_eq!(
            body["fields"]["attachment_ids.0"], "too_long",
            "{name}: {body}"
        );
    }
    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert!(page.body["messages"].as_array().unwrap().is_empty());
    // The same layouts with a small picture behind them.
    let small_len = late_jpeg.len() - fixtures::jpeg(1, 1)[8..].len();
    late_jpeg.truncate(small_len);
    late_jpeg.extend_from_slice(&fixtures::jpeg(640, 480)[8..]);
    // At the bounds, and where the size is not in the prefix, as before.
    for (name, content_type, bytes) in [
        ("edge.png", "image/png", fixtures::png(16384, 4096)),
        ("square.png", "image/png", fixtures::png(8192, 8192)),
        ("comments.jpg", "image/jpeg", late_jpeg),
        ("comments.gif", "image/gif", gif_with_late_frame(640, 480)),
    ] {
        let id = upload(&mut owner, &channel_id, name, content_type, &bytes).await;
        let (status, body) = post_files(&mut owner, &channel_id, &[id]).await;
        assert_eq!(status, StatusCode::CREATED, "{name}: {body}");
    }
}

/// GEL-45: a picture whose size even the whole file does not show could
/// make every viewer's browser decode any size, so it is refused as not
/// matching its type, again on a retry. A file shown as a download is not
/// measured.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picture_without_a_readable_size_is_refused(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    // A JPEG cut off before its frame header, and a PNG before its size.
    let mut cut_jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
    cut_jpeg.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    let short_png = PNG[..16].to_vec();
    for (name, content_type, bytes) in [
        ("cut.jpg", "image/jpeg", cut_jpeg),
        ("short.png", "image/png", short_png),
    ] {
        let id = upload(&mut owner, &channel_id, name, content_type, &bytes).await;
        for _ in 0..2 {
            let (status, body) =
                post_files(&mut owner, &channel_id, std::slice::from_ref(&id)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
            assert_eq!(
                body["fields"]["attachment_ids.0"], "mismatch",
                "{name}: {body}"
            );
        }
    }
    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert!(page.body["messages"].as_array().unwrap().is_empty());
    let id = upload(&mut owner, &channel_id, "notes.txt", "text/plain", b"hello").await;
    let (status, body) = post_files(&mut owner, &channel_id, &[id]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// A GIF with a 1×1 screen whose first frame, of the given size, comes
/// after a comment extension of about 6 KiB.
fn gif_with_late_frame(width: u16, height: u16) -> Vec<u8> {
    let mut gif = b"GIF89a\x01\0\x01\0\0\0\0".to_vec();
    gif.extend_from_slice(&[0x21, 0xfe]);
    for _ in 0..24 {
        gif.push(255);
        gif.extend_from_slice(&[b'x'; 255]);
    }
    gif.push(0);
    gif.extend_from_slice(&[0x2c, 0, 0, 0, 0]);
    gif.extend_from_slice(&width.to_le_bytes());
    gif.extend_from_slice(&height.to_le_bytes());
    gif.extend_from_slice(&[0, 2, 2, 0x4c, 0x01, 0, b';']);
    gif
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn renamed_html_is_served_as_plain_text_download(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let html = b"<!doctype html><script>alert(1)</script>";
    let id = upload(&mut owner, &channel_id, "notes.txt", "text/plain", html).await;
    let (status, body) = post_files(&mut owner, &channel_id, std::slice::from_ref(&id)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, headers, bytes) = member
        .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "text/plain");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"notes.txt\""
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(bytes, html);
}

/// GEL-305: any type goes up. What the server does not know is stored as
/// `application/octet-stream` and only ever a download, whichever link
/// asks for it; so are HTML, SVG and XML, which could run script.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn any_other_type_is_a_download_only(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    for (name, declared, content) in [
        (
            "brief.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            &b"PK\x03\x04word"[..],
        ),
        ("setup.exe", "application/x-msdownload", b"MZ\x90\0\x03"),
        ("film.mkv", "video/x-matroska", b"\x1A\x45\xDF\xA3"),
        ("seite.html", "text/html", b"<script>alert(1)</script>"),
        ("logo.svg", "image/svg+xml", b"<svg onload='alert(1)'/>"),
        ("daten.xml", "text/xml", b"<?xml version='1.0'?><a/>"),
        ("notiz.xyz", "application/octet-stream", b"\0\x01\x02"),
    ] {
        let signed = presign_ok(
            &mut owner,
            &channel_id,
            name,
            declared,
            content.len() as i64,
        )
        .await;
        // The upload is signed with the stored type, not the declared one.
        assert_eq!(
            signed["headers"]["Content-Type"], "application/octet-stream",
            "{name}"
        );
        let id = signed["id"].as_str().unwrap().to_owned();
        put_object(&owner, &id, "application/octet-stream", content).await;
        let (status, body) = post_files(&mut owner, &channel_id, std::slice::from_ref(&id)).await;
        assert_eq!(status, StatusCode::CREATED, "{name}: {body}");
        let shown = &body["attachments"][0];
        assert_eq!(shown["filename"], name);
        assert_eq!(shown["content_type"], "application/octet-stream", "{name}");

        for query in ["", "?download=1", "?size=400"] {
            let (status, headers, bytes) = member
                .send_raw(Method::GET, &format!("/api/attachments/{id}{query}"), None)
                .await;
            assert_eq!(status, StatusCode::OK, "{name}{query}");
            assert_eq!(headers["content-type"], "application/octet-stream");
            assert_eq!(
                headers["content-disposition"],
                format!("attachment; filename=\"{name}\"")
            );
            assert_eq!(headers["x-content-type-options"], "nosniff");
            assert_eq!(headers["content-security-policy"], "sandbox");
            assert_eq!(bytes, content, "{name}{query}");
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn video_and_audio_play_inline(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let webm = [0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81];
    let ogg = b"OggS\0\x02\0\0";
    let video = upload(&mut owner, &channel_id, "clip.webm", "video/webm", &webm).await;
    let audio = upload(&mut owner, &channel_id, "voice.ogg", "audio/ogg", ogg).await;
    let (status, body) = post_files(&mut owner, &channel_id, &[video.clone(), audio.clone()]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    for (id, kind, name) in [
        (&video, "video/webm", "clip.webm"),
        (&audio, "audio/ogg", "voice.ogg"),
    ] {
        let (status, headers, _) = member
            .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], kind);
        assert_eq!(
            headers["content-disposition"],
            format!("inline; filename=\"{name}\"")
        );
    }
}

/// Review of #255: Excel CSVs on German systems are Windows-1252, its
/// "Unicode text" is UTF-16; both are text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn text_in_other_encodings_is_accepted(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let latin = upload(
        &mut owner,
        &channel_id,
        "preise.csv",
        "text/csv",
        b"Gr\xF6\xDFe;Preis\n",
    )
    .await;
    let utf16 = upload(
        &mut owner,
        &channel_id,
        "liste.txt",
        "text/plain",
        b"\xFF\xFEa\0;\0b\0",
    )
    .await;
    let (status, body) = post_files(&mut owner, &channel_id, &[latin, utf16]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// Review of #255: up to ten files go up one after another; the first must
/// still bind after a slow set, not only within its own upload link.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pending_upload_outlives_its_upload_link(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let id = upload(&mut owner, &channel_id, "a.png", "image/png", PNG).await;
    let left: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM expires_at - now())::float8 FROM attachments WHERE id = $1",
    )
    .bind(uuid::Uuid::parse_str(&id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(left > 3000.0 && left <= 3600.0, "{left}");
}

/// #348: with uploads through the API, the presign answer names the API's
/// own link and every header the client must send, CSRF included, so a
/// client that only replays those headers (as `putPresigned` always did)
/// uploads, binds and downloads without ever seeing MinIO.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn proxied_upload_and_download_stay_on_the_app_origin(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let signed = presign_ok(
        &mut owner,
        &channel_id,
        "Bär.png",
        "image/png",
        PNG.len() as i64,
    )
    .await;
    let id = signed["id"].as_str().unwrap().to_owned();
    assert_eq!(
        signed["upload_url"],
        format!("/api/attachments/{id}/upload")
    );
    assert_eq!(
        signed["headers"]["X-CSRF-Token"].as_str(),
        owner.csrf.as_deref()
    );

    let (status, body) = owner.put_upload(&signed, PNG.to_vec(), |_| {}).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (status, body) = post_files(&mut owner, &channel_id, std::slice::from_ref(&id)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, headers, bytes) = member
        .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["content-length"], PNG.len().to_string());
    assert_eq!(headers["cache-control"], "private, max-age=3600");
    assert_eq!(headers["vary"], "Cookie");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["content-security-policy"], "sandbox");
    assert_eq!(
        headers["content-disposition"],
        "inline; filename=\"B_r.png\"; filename*=UTF-8''B%C3%A4r.png"
    );

    let (status, headers, bytes) = member
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{id}?download=1"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["cache-control"], "private, no-store");
    assert!(
        headers["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment; ")
    );

    // Bound now: the link is spent, as MinIO's would be for the bind check.
    let (status, _) = owner.put_upload(&signed, PNG.to_vec(), |_| {}).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// #348: the API's upload link keeps the rules of MinIO's signed one: only
/// the uploader, with the CSRF header, the signed type and the signed size.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn proxied_upload_keeps_the_rules_of_a_signed_link(pool: PgPool) {
    use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let signed = presign_ok(
        &mut owner,
        &channel_id,
        "a.png",
        "image/png",
        PNG.len() as i64,
    )
    .await;
    let id = signed["id"].as_str().unwrap().to_owned();
    let stored = |client: &Client| {
        let store = client.store.clone();
        let key = format!("att/{id}");
        async move { store.head(&key).await.is_ok() }
    };

    // Another member, with their own valid CSRF pair: not their upload.
    let mut foreign = signed.clone();
    foreign["headers"]["X-CSRF-Token"] = json!(member.csrf.clone().unwrap());
    let (status, _) = member.put_upload(&foreign, PNG.to_vec(), |_| {}).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = owner
        .put_upload(&signed, PNG.to_vec(), |headers| {
            headers.remove("x-csrf-token");
        })
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = owner
        .put_upload(&signed, PNG.to_vec(), |headers| {
            headers.insert(CONTENT_TYPE, "text/html".parse().unwrap());
        })
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"]["content_type"], "invalid");

    let mut longer = PNG.to_vec();
    longer.push(0);
    let (status, body) = owner.put_upload(&signed, longer, |_| {}).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"]["size"], "invalid");

    // A Content-Length that lies about the body is caught by the store.
    let (status, body) = owner
        .put_upload(&signed, PNG[..4].to_vec(), |headers| {
            headers.insert(CONTENT_LENGTH, PNG.len().into());
        })
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"]["size"], "invalid");
    assert!(!stored(&owner).await, "nothing was stored yet");

    let (status, _) = owner.put_upload(&signed, PNG.to_vec(), |_| {}).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(stored(&owner).await);
}

/// #348: past its ten minutes the API's upload link is gone like MinIO's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn proxied_upload_link_expires_with_put_ttl(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let signed = presign_ok(
        &mut owner,
        &channel_id,
        "a.png",
        "image/png",
        PNG.len() as i64,
    )
    .await;
    sqlx::query("UPDATE attachments SET created_at = now() - interval '11 minutes' WHERE id = $1")
        .bind(uuid::Uuid::parse_str(signed["id"].as_str().unwrap()).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = owner.put_upload(&signed, PNG.to_vec(), |_| {}).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// GEL-329: without `read_history` a file of a message from before the
/// member joined is not found; one sent since is.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_read_history_older_files_are_not_found(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);
    let old = upload(&mut owner, &channel_id, "alt.png", "image/png", PNG).await;
    let (status, body) = post_files(&mut owner, &channel_id, std::slice::from_ref(&old)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let new = upload(&mut owner, &channel_id, "neu.png", "image/png", PNG).await;
    let (status, since) = post_files(&mut owner, &channel_id, std::slice::from_ref(&new)).await;
    assert_eq!(status, StatusCode::CREATED, "{since}");
    sqlx::query(
        "UPDATE server_members SET joined_at = (SELECT created_at FROM messages WHERE id = $1::uuid) \
         WHERE server_id = $2::uuid AND user_id = $3::uuid",
    )
    .bind(since["id"].as_str().unwrap())
    .bind(server_id)
    .bind(member.user_id())
    .execute(&pool)
    .await
    .unwrap();
    let mut base = async |flags: Value| {
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/servers/{server_id}"),
                Some(json!({ "member_permissions": flags })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    };
    let status_of = async |client: &mut Client, id: &str| {
        let (status, _, _) = client
            .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
            .await;
        status
    };

    base(json!(["view_channels", "send_messages"])).await;
    assert_eq!(status_of(&mut member, &old).await, StatusCode::NOT_FOUND);
    assert_eq!(status_of(&mut member, &new).await, StatusCode::OK);
    base(json!(["view_channels", "send_messages", "read_history"])).await;
    assert_eq!(status_of(&mut member, &old).await, StatusCode::OK);
}

const OGG: &[u8] = b"OggS\0\x02 and the rest of a recording";

async fn presign_voice(client: &mut Client, channel_id: &str, voice: Value) -> (StatusCode, Value) {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(json!({
                "filename": "Sprachnachricht.ogg",
                "content_type": "audio/ogg; codecs=opus",
                "size": OGG.len(),
                "voice": voice,
            })),
        )
        .await;
    (res.status, res.body)
}

async fn upload_voice(client: &mut Client, channel_id: &str, duration_ms: i64) -> (String, Value) {
    let voice = json!({ "duration_ms": duration_ms, "waveform": STANDARD.encode([128u8; 100]) });
    let (status, signed) = presign_voice(client, channel_id, voice.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{signed}");
    assert_eq!(signed["attachment"]["voice"], voice);
    let id = signed["id"].as_str().unwrap().to_owned();
    put_object(client, &id, "audio/ogg", OGG).await;
    (id, voice)
}

/// GEL-309: every reader gets the length and the waveform with the message,
/// a reply says what it answers, and any other file names neither.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_message_carries_its_length_and_waveform(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let (id, voice) = upload_voice(&mut owner, &channel_id, 42_000).await;
    let (status, sent) = post_files(&mut owner, &channel_id, &[id]).await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    let plain = upload(&mut owner, &channel_id, "a.ogg", "audio/ogg", OGG).await;
    let (status, file) = post_files(&mut owner, &channel_id, &[plain]).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");

    for answered in [&sent, &file] {
        let res = member
            .send(
                Method::POST,
                &format!("/api/channels/{channel_id}/messages"),
                Some(json!({ "content": "ja", "reply_to": answered["id"] })),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let page = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages[0]["attachments"][0]["voice"], voice);
    assert!(messages[1]["attachments"][0].get("voice").is_none());
    assert_eq!(messages[2]["reply"]["voice_ms"], 42_000);
    assert!(messages[3]["reply"].get("voice_ms").is_none());

    let shared = member
        .send(
            Method::GET,
            &format!(
                "/api/servers/{}/attachments",
                server["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(shared.body[1]["voice"], voice, "{}", shared.body);
    let forwarded = member
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "forward_of": sent["id"] })),
        )
        .await;
    assert_eq!(forwarded.body["attachments"][0]["voice"], voice);
}

/// GEL-309: the length and the waveform are the sender's claims, within
/// bounds.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_message_with_a_bad_length_or_waveform_is_refused(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let waveform = STANDARD.encode([1u8; 64]);
    for (voice, fields) in [
        (
            json!({ "duration_ms": 600_001, "waveform": waveform }),
            json!({ "duration_ms": "too_long" }),
        ),
        (
            json!({ "duration_ms": 1000, "waveform": STANDARD.encode([1u8; 200]) }),
            json!({ "waveform": "invalid" }),
        ),
        (
            json!({}),
            json!({ "duration_ms": "required", "waveform": "invalid" }),
        ),
    ] {
        let (status, body) = presign_voice(&mut owner, &channel_id, voice).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["fields"], fields, "{body}");
    }
}

/// GEL-309: a voice message is a message of its own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_message_takes_no_text_and_no_other_file(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let (voice, _) = upload_voice(&mut owner, &channel_id, 1000).await;
    let picture = upload(&mut owner, &channel_id, "a.png", "image/png", PNG).await;
    let path = format!("/api/channels/{channel_id}/messages");

    for body in [
        json!({ "content": "hör mal", "attachment_ids": [voice] }),
        json!({ "content": "", "attachment_ids": [picture, voice] }),
    ] {
        let res = owner.send(Method::POST, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["attachment_ids"], "exclusive");
    }
    // The refusals kept the upload.
    let (status, sent) = post_files(&mut owner, &channel_id, &[voice]).await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    let edit = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", sent["id"].as_str().unwrap()),
            Some(json!({ "content": "doch Text" })),
        )
        .await;
    assert_eq!(
        edit.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        edit.body
    );
    assert_eq!(edit.body["fields"]["attachment_ids"], "exclusive");
}

/// GEL-112: the sender marks a file as a spoiler, everyone reads the mark,
/// and only the author changes it. That is no edit of the text: the message
/// is not marked edited, but its revision goes up, so every client takes it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_author_marks_files_as_spoilers(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel = text_channel_id(&server);
    let ending = upload(&mut owner, &channel, "ending.png", "image/png", PNG).await;
    let poster = upload(&mut owner, &channel, "poster.png", "image/png", PNG).await;
    let path = format!("/api/channels/{channel}/messages");

    let stranger = owner
        .send(
            Method::POST,
            &path,
            Some(json!({
                "attachment_ids": [&ending],
                "attachment_spoilers": { &poster: true },
            })),
        )
        .await;
    assert_eq!(stranger.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(stranger.body["fields"]["attachment_spoilers"], "invalid");

    let sent = owner
        .send(
            Method::POST,
            &path,
            Some(json!({
                "attachment_ids": [&ending, &poster],
                "attachment_spoilers": { &ending: true, &poster: false },
            })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let marks = |message: &Value| {
        let files = message["attachments"].as_array().unwrap();
        files
            .iter()
            .map(|file| file.get("spoiler") == Some(&json!(true)))
            .collect::<Vec<_>>()
    };
    assert_eq!(marks(&sent.body), [true, false], "{}", sent.body);
    let page = member.send(Method::GET, &path, None).await;
    assert_eq!(marks(&page.body["messages"][0]), [true, false]);
    let shared = member
        .send(
            Method::GET,
            &format!(
                "/api/servers/{}/attachments",
                server["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(shared.body[0]["spoiler"], true, "{}", shared.body);
    assert!(shared.body[1].get("spoiler").is_none(), "{}", shared.body);

    let message = format!("/api/messages/{}", sent.body["id"].as_str().unwrap());
    let swap = json!({ "attachment_spoilers": { &ending: false, &poster: true } });
    let refused = member
        .send(Method::PATCH, &message, Some(swap.clone()))
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    let edited = owner.send(Method::PATCH, &message, Some(swap)).await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(marks(&edited.body), [false, true], "{}", edited.body);
    assert!(edited.body["edited_at"].is_null(), "{}", edited.body);
    assert!(edited.body["revision"].as_i64() > sent.body["revision"].as_i64());

    // With a new text, and for a file that goes with the same edit.
    let both = owner
        .send(
            Method::PATCH,
            &message,
            Some(json!({
                "content": "Das Ende",
                "attachment_spoilers": { &ending: true, &poster: false },
                "remove_attachment_ids": [&poster],
            })),
        )
        .await;
    assert_eq!(both.status, StatusCode::OK, "{}", both.body);
    assert_eq!(both.body["content"], "Das Ende");
    assert_eq!(marks(&both.body), [true], "{}", both.body);
    let page = member.send(Method::GET, &path, None).await;
    assert_eq!(marks(&page.body["messages"][0]), [true]);
}
