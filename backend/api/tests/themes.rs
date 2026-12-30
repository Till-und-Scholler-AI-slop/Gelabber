use crate::common;
use axum::http::{Method, StatusCode};
use common::Client;
use common::ws::{self, connect, until};
use serde_json::{Value, json};
use sqlx::PgPool;
const V2: &str = "/api/me/themes/v2";

fn doc() -> Value {
    full(0, "nord", "light", "dark", json!([]))
}
fn custom() -> Value {
    json!({"version":1,"id":"custom-11111111-1111-4111-8111-111111111111","name":"Mein Theme","mode":"dark","style":"soft","colors":{"background":"#17191a","panel":"#1d2021","surface":"#272b2d","rail":"#131617","text":"#eef0ee","muted":"#a4abb1","accent":"#f3b752","border":"#2c3032"}})
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn themes_are_private_revision_checked_and_cascade(pool: PgPool) {
    let mut a = Client::new(pool.clone());
    a.bootstrap().await;
    assert_eq!(
        a.send(Method::GET, V2, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    a.register("themes-a@example.com", "correct horse battery", "Themes A")
        .await;
    assert_eq!(a.send(Method::GET, V2, None).await.body["revision"], 0);
    let first = a.send(Method::PUT, V2, Some(doc())).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["revision"], 1);
    assert_eq!(
        a.send(Method::PUT, V2, Some(doc())).await.status,
        StatusCode::CONFLICT
    );
    let mut changed = first.body;
    changed["active"] = custom()["id"].clone();
    changed["customThemes"] = json!([custom()]);
    assert_eq!(
        a.send(Method::PUT, V2, Some(changed.clone())).await.status,
        StatusCode::OK
    );
    assert_eq!(
        a.send(Method::PUT, V2, Some(changed)).await.status,
        StatusCode::CONFLICT
    );
    let saved = a.send(Method::GET, V2, None).await.body;
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["customThemes"][0], custom());
    let mut b = Client::new(pool.clone());
    b.bootstrap().await;
    b.register("themes-b@example.com", "correct horse battery", "Themes B")
        .await;
    assert_eq!(
        b.send(Method::GET, V2, None).await.body["customThemes"],
        json!([])
    );
    a.csrf = None;
    assert_eq!(
        a.send(Method::PUT, V2, Some(saved)).await.status,
        StatusCode::FORBIDDEN
    );
    sqlx::query("DELETE FROM users WHERE email = 'themes-a@example.com'")
        .execute(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM account_themes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn rejects_invalid_themes_without_writing(pool: PgPool) {
    let mut a = Client::new(pool);
    a.bootstrap().await;
    a.register(
        "themes-invalid@example.com",
        "correct horse battery",
        "Theme",
    )
    .await;
    let mut invalid = doc();
    invalid["customThemes"] = json!([custom()]);
    invalid["customThemes"][0]["colors"]["accent"] = json!("url(https://bad)");
    assert_eq!(
        a.send(Method::PUT, V2, Some(invalid)).await.status,
        StatusCode::BAD_REQUEST
    );
    let mut invalid = doc();
    invalid["customThemes"] = json!([custom()]);
    invalid["customThemes"][0]["css"] = json!("body{}");
    assert_eq!(
        a.send(Method::PUT, V2, Some(invalid)).await.status,
        StatusCode::BAD_REQUEST
    );
    let mut invalid = doc();
    invalid["active"] = json!("unknown");
    assert_eq!(
        a.send(Method::PUT, V2, Some(invalid)).await.status,
        StatusCode::BAD_REQUEST
    );
    let mut invalid = doc();
    invalid["customThemes"] = Value::Array(vec![custom(); 51]);
    assert_eq!(
        a.send(Method::PUT, V2, Some(invalid)).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(a.send(Method::GET, V2, None).await.body["revision"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_devices_cannot_overwrite_each_other(pool: PgPool) {
    let mut a = Client::new(pool.clone());
    a.bootstrap().await;
    a.register("themes-race@example.com", "correct horse battery", "Theme")
        .await;
    let initial = a.send(Method::PUT, V2, Some(doc())).await.body;
    let mut b = Client::new(pool);
    b.jar = a.jar.clone();
    b.csrf = a.csrf.clone();
    let mut other = initial.clone();
    other["active"] = json!("gruvbox");
    let (one, two) = tokio::join!(
        a.send(Method::PUT, V2, Some(initial)),
        b.send(Method::PUT, V2, Some(other))
    );
    assert!(
        (one.status == StatusCode::OK && two.status == StatusCode::CONFLICT)
            || (two.status == StatusCode::OK && one.status == StatusCode::CONFLICT)
    );
    let read = b.send(Method::GET, V2, None).await;
    assert_eq!(read.body["revision"], 2);
    let winning = if one.status == StatusCode::OK {
        one.body
    } else {
        two.body
    };
    assert_eq!(read.body, winning);
}

/// A custom theme with its own sidebar text; `n` makes the id.
fn with_sidebars(n: u8, mode: &str) -> Value {
    let mut theme = custom();
    theme["version"] = json!(2);
    theme["id"] = json!(format!("custom-{n:08}-1111-4111-8111-111111111111"));
    theme["mode"] = json!(mode);
    theme["colors"]["sidebarText"] = json!("#ffffff");
    theme["colors"]["sidebarMuted"] = json!("#cccccc");
    theme
}

fn full(revision: i64, active: &str, light: &str, dark: &str, custom: Value) -> Value {
    json!({"version":2,"revision":revision,"active":active,
        "system":{"light":light,"dark":dark},"useServerAccents":true,"customThemes":custom})
}

async fn account(pool: PgPool, email: &str) -> Client {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    client
        .register(email, "correct horse battery", "Theme")
        .await;
    client
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn system_takes_one_theme_of_each_mode(pool: PgPool) {
    let mut a = account(pool, "themes-pair@example.com").await;
    let fresh = a.send(Method::GET, V2, None).await.body;
    assert_eq!(fresh, full(0, "dark", "light", "dark", json!([])));

    let light = with_sidebars(1, "light");
    let id = light["id"].as_str().unwrap();
    let doc = full(0, "system", id, "nord", json!([light]));
    let saved = a.send(Method::PUT, V2, Some(doc.clone())).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    let mut stored = doc;
    stored["revision"] = json!(1);
    assert_eq!(a.send(Method::GET, V2, None).await.body, stored);

    for (light, dark) in [
        ("nord", "dark"),
        ("light", "rose-pine"),
        ("light", id),
        ("system", "dark"),
        ("light", "unknown"),
    ] {
        let doc = full(1, "system", light, dark, stored["customThemes"].clone());
        let res = a.send(Method::PUT, V2, Some(doc)).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{light}, {dark}");
    }
    assert_eq!(a.send(Method::GET, V2, None).await.body, stored);
}

/// "Use server accent colours" (GEL-232) is on until it is switched off, for
/// a client too that leaves it out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn server_accents_are_on_until_switched_off(pool: PgPool) {
    let mut a = account(pool, "themes-accents@example.com").await;
    let mut doc = full(0, "nord", "light", "dark", json!([]));
    doc.as_object_mut().unwrap().remove("useServerAccents");
    let saved = a.send(Method::PUT, V2, Some(doc)).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    assert_eq!(saved.body["useServerAccents"], true);
    let mut off = saved.body;
    off["useServerAccents"] = json!(false);
    let res = a.send(Method::PUT, V2, Some(off)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let read = a.send(Method::GET, V2, None).await.body;
    assert_eq!(read["useServerAccents"], false);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn sidebar_colours_come_as_a_pair_and_in_version_2(pool: PgPool) {
    let mut a = account(pool, "themes-sidebars@example.com").await;
    let mut half = with_sidebars(1, "dark");
    half["colors"]
        .as_object_mut()
        .unwrap()
        .remove("sidebarMuted");
    let mut old = with_sidebars(1, "dark");
    old["version"] = json!(1);
    let mut bad = with_sidebars(1, "dark");
    bad["colors"]["sidebarText"] = json!("white");
    for theme in [half, old, bad] {
        let doc = full(0, "dark", "light", "dark", json!([theme]));
        let res = a.send(Method::PUT, V2, Some(doc)).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{theme}");
    }
    // Nor is a document of version 1 taken.
    let mut one = doc();
    one["version"] = json!(1);
    let res = a.send(Method::PUT, V2, Some(one)).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
}

/// Gradients (GEL-229): two colours at one of five angles, in version 2 only.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn gradients_have_a_colour_and_a_fixed_angle(pool: PgPool) {
    let mut a = account(pool, "themes-gradients@example.com").await;
    let with = |gradients: Value| {
        let mut theme = custom();
        theme["version"] = json!(2);
        theme["gradients"] = gradients;
        theme
    };
    let mut old = with(json!({"accent": {"to": "#ffcc00", "angle": 90}}));
    old["version"] = json!(1);
    for theme in [
        old,
        with(json!({})),
        with(json!({"rail": {"to": "#ffcc00", "angle": 90}})),
        with(json!({"accent": {"to": "url(https://bad)", "angle": 90}})),
        with(json!({"accent": {"to": "#ffcc00", "angle": 60}})),
        with(json!({"accent": {"to": "#ffcc00", "angle": "90deg"}})),
        with(json!({"accent": {"to": "#ffcc00"}})),
        with(json!({"accent": {"to": "#ffcc00", "angle": 90, "via": "#ffffff"}})),
    ] {
        let doc = full(0, "dark", "light", "dark", json!([theme]));
        let res = a.send(Method::PUT, V2, Some(doc)).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{theme}");
    }
    for (revision, angle) in [0, 45, 90, 135, 180].into_iter().enumerate() {
        let theme = with(json!({
            "background": {"to": "#202a38", "angle": angle},
            "sidebar": {"to": "#2a2036", "angle": angle},
            "accent": {"to": "#ff8a5c", "angle": angle},
        }));
        let doc = full(revision as i64, "dark", "light", "dark", json!([theme]));
        let res = a.send(Method::PUT, V2, Some(doc)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let read = a.send(Method::GET, V2, None).await.body;
        assert_eq!(read["customThemes"][0], theme);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_document_stored_before_version_2_still_loads(pool: PgPool) {
    let mut a = account(pool.clone(), "themes-old@example.com").await;
    let id = custom()["id"].clone();
    let old = json!({"version":1,"revision":4,"active":id,"customThemes":[custom()]});
    sqlx::query(
        "INSERT INTO account_themes (user_id, revision, document) \
         SELECT id, 4, $1 FROM users WHERE email = 'themes-old@example.com'",
    )
    .bind(&old)
    .execute(&pool)
    .await
    .unwrap();
    let read = a.send(Method::GET, V2, None).await.body;
    let id = id.as_str().unwrap();
    assert_eq!(read, full(4, id, "light", "dark", json!([custom()])));
    let res = a.send(Method::PUT, V2, Some(read)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_high_contrast_themes_can_be_picked(pool: PgPool) {
    let mut a = account(pool, "themes-contrast@example.com").await;
    let (light, dark) = ("high-contrast-light", "high-contrast-dark");
    for (revision, active) in [(0, dark), (1, light)] {
        let doc = full(revision, active, light, dark, json!([]));
        let res = a.send(Method::PUT, V2, Some(doc)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["active"], active);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_own_devices_hear_of_a_theme_change(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = Client::from_state(state.clone());
    let mut bob = Client::from_state(state);
    for (client, email) in [(&mut ada, "ada@example.com"), (&mut bob, "bob@example.com")] {
        client.bootstrap().await;
        client
            .register(email, "correct horse battery", "Theme")
            .await;
    }
    // Bob is one change ahead, so that a notice tells whose it is.
    let res = bob.send(Method::PUT, V2, Some(doc())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut ada_ws = connect(addr, &ada).await;
    let mut bob_ws = connect(addr, &bob).await;
    ws::registered(&mut ada_ws).await;
    ws::registered(&mut bob_ws).await;
    let th = |f: &Value| f["op"] == "th";

    let res = ada.send(Method::PUT, V2, Some(doc())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(until(&mut ada_ws, th).await, json!({ "op": "th", "n": 1 }));
    let next = full(1, "system", "light", "nord", json!([]));
    let res = ada.send(Method::PUT, V2, Some(next.clone())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(until(&mut ada_ws, th).await, json!({ "op": "th", "n": 2 }));

    // The first notice Bob hears is that of their own change.
    let res = bob.send(Method::PUT, V2, Some(next)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(until(&mut bob_ws, th).await, json!({ "op": "th", "n": 2 }));
    let res = ada.send(Method::GET, V2, None).await;
    assert_eq!(res.body["revision"], 2);
}
