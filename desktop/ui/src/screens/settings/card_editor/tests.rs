//! The profile edited on its card, drawn against a server.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, LENA, Reply, click, click_role, launcher, lena, wait_for, wait_for_path,
    wait_for_text, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{input, type_into, value};
use crate::screens::settings::controls;

type Harness<'a> = egui_kittest::Harness<'a, crate::Launcher>;

#[derive(Debug)]
struct Dropped(std::path::PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("read on the UI thread")
    }
}

const PICTURE: &str = "Bild hinzufügen";
const BANNER: &str = "Banner hinzufügen";

/// Waits for the save bar, saves, and waits until it is done.
fn save(harness: &mut Harness<'_>) {
    wait_for(harness, "the save bar", |h| {
        h.query_by_label("Speichern").is_some()
    });
    wait_until_idle(harness);
    click_role(harness, Role::Button, "Speichern");
    wait_for(harness, "the save", |h| {
        h.query_by_label("Speichern").is_none()
    });
}

/// A dropped banner waits for "Speichern" and then lands in the
/// client's session, not only in the card: the rest of the app (the
/// user panel, profile popouts) reads it there.
#[test]
fn an_uploaded_banner_reaches_the_session() {
    let config = TempConfig::new("banner-upload");
    let api = FakeApi::start(true, |method, path, _| {
        (method == "PUT" && path == "/me/banner").then(|| {
            let mut user = lena();
            user["banner_url"] = "/api/banners/neu.png".into();
            Reply::json(user)
        })
    });
    let client = gelabber_client::Client::new(&api.origin).expect("client");
    let watched = client.clone();
    let mut harness = crate::app::testkit::launcher_with(&api, client, "/settings/profile");
    wait_for(&mut harness, "the card", |h| {
        h.query_by_label(BANNER).is_some()
    });
    let file = config.dir.join("banner.png");
    image::RgbaImage::from_pixel(96, 32, image::Rgba([200, 40, 40, 255]))
        .save(&file)
        .expect("png");
    // On the banner's block: a drop anywhere else is the picture.
    let at = harness.get_by_label(BANNER).rect().center();
    harness.event(egui::Event::PointerMoved(at));
    harness
        .input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(file)));
    wait_for(&mut harness, "the crop dialog", |h| {
        h.query_by_label("Bild zuschneiden").is_some()
    });
    assert!(!api.saw("PUT /me/banner"));
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "the banner on the card", |h| {
        h.query_by_label("Banner ändern").is_some()
    });
    assert!(!api.saw("PUT /me/banner"));
    save(&mut harness);
    let banner = || watched.with_state(|s| s.me().and_then(|u| u.banner_url.clone()));
    assert_eq!(banner().as_deref(), Some("/api/banners/neu.png"));
    assert!(api.saw("PUT /me/banner"));
}

/// The avatar uploads the stand-in took: each body after its content
/// type.
type Uploads = Arc<Mutex<Vec<Vec<u8>>>>;

/// The profile page with the avatar uploads it took.
fn avatar_page(name: &str) -> (TempConfig, FakeApi, Uploads, Harness<'static>) {
    let uploads = Uploads::default();
    let config = TempConfig::new(name);
    let kept = uploads.clone();
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", "/auth/session") => Some(Reply::json(json!({
            "user": lena(), "csrf_token": "csrf", "operator": false,
        }))),
        ("PUT", "/me/avatar") => {
            let mut sent = crate::app::testkit::content_type().into_bytes();
            sent.push(b' ');
            sent.extend(crate::app::testkit::raw_body());
            kept.lock().push(sent);
            let mut user = lena();
            user["avatar_url"] = "/api/avatars/neu.jpg".into();
            Some(Reply::json(user))
        }
        _ => None,
    });
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label(PICTURE).is_some()
    });
    (config, api, uploads, harness)
}

/// Drops `file` on the page away from the banner: the picture's.
fn drop_picture(harness: &mut Harness<'_>, file: std::path::PathBuf) {
    // Once no dialog of the frame before covers the page.
    wait_until_idle(harness);
    let at = harness.get_by_label(PICTURE).rect().center();
    harness.event(egui::Event::PointerMoved(at));
    harness
        .input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(file)));
}

fn crop_open(h: &Harness<'_>) -> bool {
    h.query_by_label("Bild zuschneiden").is_some()
}

/// GEL-328: a dropped picture opens the crop dialog and uploads
/// nothing; the crop shows on the card and "Speichern" uploads it at
/// 256×256.
#[test]
fn a_dropped_picture_uploads_once_applied() {
    let (config, api, uploads, mut harness) = avatar_page("crop-apply");
    let file = config.dir.join("wide.png");
    image::RgbaImage::from_pixel(400, 300, image::Rgba([40, 160, 40, 255]))
        .save(&file)
        .expect("png");
    drop_picture(&mut harness, file);
    wait_for(&mut harness, "the crop dialog", crop_open);
    wait_until_idle(&mut harness);
    assert!(!api.saw("PUT /me/avatar"));
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "the picture on the card", |h| {
        h.query_by_label("Bild ändern").is_some()
    });
    assert!(!crop_open(&harness) && !api.saw("PUT /me/avatar"));
    save(&mut harness);
    assert_cropped(&uploads);
}

/// The one upload: a crop at 256×256, as JPEG or PNG.
fn assert_cropped(uploads: &Uploads) {
    let sent = uploads.lock().clone();
    assert_eq!(sent.len(), 1);
    let (kind, body) = upload(&sent[0]);
    assert!(["image/jpeg", "image/png"].contains(&kind), "{kind}");
    let picture = image::load_from_memory(body).expect("an image");
    assert_eq!((picture.width(), picture.height()), (256, 256));
}

/// An upload as kept: its content type and its body.
fn upload(sent: &[u8]) -> (&str, &[u8]) {
    let space = sent.iter().position(|b| *b == b' ').expect("a type");
    (
        std::str::from_utf8(&sent[..space]).expect("text"),
        &sent[space + 1..],
    )
}

/// GEL-330: an animated GIF within the limits skips the crop and uploads as it is, once "Hochladen" is clicked.
#[test]
fn an_animated_picture_within_the_limits_uploads_as_it_is() {
    let (config, api, uploads, mut harness) = avatar_page("animated-fits");
    let gif = crate::images::tests::animated_gif(64, 64, 3);
    let file = config.dir.join("dancing.gif");
    std::fs::write(&file, &gif).expect("gif");
    drop_picture(&mut harness, file);
    wait_for_text(&mut harness, "Animierte Bilder müssen quadratisch sein.");
    wait_until_idle(&mut harness);
    assert!(!crop_open(&harness));
    assert!(!api.saw("PUT /me/avatar"));
    click(&mut harness, "Hochladen");
    save(&mut harness);
    let sent = uploads.lock().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(upload(&sent[0]), ("image/gif", gif.as_slice()));
}

/// One outside the limits says them and offers its first frame, which
/// goes through the crop as any picture.
#[test]
fn an_animated_picture_outside_the_limits_offers_its_first_frame() {
    let (config, api, uploads, mut harness) = avatar_page("animated-outside");
    let file = config.dir.join("wide.gif");
    std::fs::write(&file, crate::images::tests::animated_gif(600, 400, 2)).expect("gif");
    drop_picture(&mut harness, file);
    wait_for_text(&mut harness, "512 × 512 Pixel, 2 MB und 200 Einzelbilder");
    assert!(!crop_open(&harness));
    click(&mut harness, "Erstes Bild verwenden");
    wait_for(&mut harness, "the crop dialog", crop_open);
    assert!(!api.saw("PUT /me/avatar"));
    click(&mut harness, "Anwenden");
    save(&mut harness);
    assert_cropped(&uploads);
}

/// Esc and "Abbrechen" close the dialog and upload nothing; a file
/// that is no picture never opens it and says so where it did before.
#[test]
fn a_cancelled_crop_uploads_nothing() {
    let (config, api, uploads, mut harness) = avatar_page("crop-cancel");
    let file = config.dir.join("square.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 40, 160, 255]))
        .save(&file)
        .expect("png");
    drop_picture(&mut harness, file.clone());
    wait_for(&mut harness, "the crop dialog", crop_open);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the dialog closed by Esc", |h| !crop_open(h));
    crate::app::testkit::wait_for_path(&mut harness, "/settings/profile");

    drop_picture(&mut harness, file);
    wait_for(&mut harness, "the crop dialog", crop_open);
    click(&mut harness, "Abbrechen");
    wait_for(&mut harness, "the dialog closed by Abbrechen", |h| {
        !crop_open(h)
    });

    let broken = config.dir.join("broken.png");
    std::fs::write(&broken, b"no picture").expect("file");
    drop_picture(&mut harness, broken);
    let unreadable = "Nur PNG, JPEG, WebP oder GIF.";
    wait_for(&mut harness, "the message under the card", |h| {
        h.query_by_role_and_label(Role::Alert, unreadable).is_some()
    });
    wait_until_idle(&mut harness);
    assert!(!crop_open(&harness));
    assert!(!api.saw("PUT /me/avatar"));
    assert!(uploads.lock().is_empty());
}

/// The accent outlines the last frame painted.
fn accent_outlines(h: &Harness<'_>) -> Vec<egui::Rect> {
    let accent = crate::theme::Theme::of(&h.ctx).c.accent;
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(r) if r.stroke.color == accent && r.stroke.width > 0.0 => {
                Some(r.rect)
            }
            _ => None,
        })
        .collect()
}

/// GEL-326: a file dragged over the page outlines what a drop lands on:
/// the banner with the pointer on it, else the picture.
#[test]
fn a_dragged_file_outlines_where_it_lands() {
    let (_config, _api, _uploads, mut harness) = avatar_page("drop-outline");
    wait_until_idle(&mut harness);
    let picture = harness.get_by_label(PICTURE).rect();
    let banner = harness.get_by_label(BANNER).rect();
    let around = |h: &Harness<'_>, block: egui::Rect| {
        accent_outlines(h).iter().any(|r| r.contains_rect(block))
    };
    assert!(!around(&harness, picture) && !around(&harness, banner));

    harness.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("bild.png".into()),
        mime: String::new(),
    });
    harness.event(egui::Event::PointerMoved(picture.center()));
    harness.run_steps(2);
    assert!(around(&harness, picture), "the picture is outlined");
    assert!(!around(&harness, banner));

    harness.event(egui::Event::PointerMoved(banner.center()));
    harness.run_steps(2);
    assert!(around(&harness, banner), "the banner is outlined");
    assert!(!around(&harness, picture));

    harness.input_mut().hovered_files.clear();
    harness.run_steps(2);
    assert!(!around(&harness, picture) && !around(&harness, banner));
}

/// The PATCHes the page sent, and the API answering them as Lena with
/// `start` applied; each one is applied on top.
fn profile_api(start: Value) -> (FakeApi, Arc<Mutex<Vec<Value>>>) {
    let (route, patches) = profile_route(start);
    (FakeApi::start(true, route), patches)
}

/// The answers of [`profile_api`], and the PATCHes it got.
#[allow(clippy::type_complexity)]
fn profile_route(
    start: Value,
) -> (
    impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static,
    Arc<Mutex<Vec<Value>>>,
) {
    let patches: Arc<Mutex<Vec<Value>>> = Arc::default();
    let user = Arc::new(Mutex::new(lena()));
    for (key, value) in start.as_object().expect("fields") {
        user.lock()[key] = value.clone();
    }
    let kept = patches.clone();
    let route = move |method: &str, path: &str, body: &str| match (method, path) {
        ("GET", "/auth/session") => Some(Reply::json(json!({
            "user": user.lock().clone(), "csrf_token": "csrf", "operator": false
        }))),
        ("GET", "/me") => Some(Reply::json(user.lock().clone())),
        ("PATCH", "/me") => {
            let patch: Value = serde_json::from_str(body).expect("json");
            let mut current = user.lock();
            for (key, value) in patch.as_object().expect("fields") {
                current[key] = match value.as_str() {
                    Some("") => Value::Null,
                    _ => value.clone(),
                };
            }
            kept.lock().push(patch);
            Some(Reply::json(current.clone()))
        }
        _ => None,
    };
    (route, patches)
}

/// The multi-line field labelled `label`, and its text.
fn area_text(harness: &Harness<'_>, label: &str) -> String {
    harness
        .query_all_by_label(label)
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::MultilineTextInput)
        .and_then(|n| n.accesskit_node().value())
        .unwrap_or_default()
}

/// GEL-87: 300 characters, the formatting marks counted, save.
#[test]
fn about_me_saves_three_hundred_characters() {
    let _config = TempConfig::new("profile-bio-300");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Über mich").is_some()
    });
    let bio = format!("**{}**", "a".repeat(296));
    harness
        .query_all_by_label("Über mich")
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::MultilineTextInput)
        .expect("the field")
        .focus();
    harness.step();
    harness.event(egui::Event::Text(bio.clone()));
    save(&mut harness);
    assert_eq!(*patches.lock(), vec![json!({ "bio": bio })]);
}

/// GEL-87: the emoji button beside "About me" puts the emoji where the
/// caret was, and the caret goes on behind it.
#[test]
fn the_emoji_button_inserts_at_the_caret() {
    let _config = TempConfig::new("profile-bio-emoji");
    let (api, _) = profile_api(json!({ "bio": "Hallo Welt" }));
    let mut harness = launcher(&api, "/settings/profile");
    // The whole page in the window.
    harness.set_size(egui::vec2(1280.0, 2400.0));
    wait_for(&mut harness, "the bio", |h| {
        area_text(h, "Über mich") == "Hallo Welt"
    });
    harness
        .query_all_by_label("Über mich")
        .find(|n| n.accesskit_node().role() == Role::MultilineTextInput)
        .expect("the field")
        .focus();
    harness.step();
    harness.key_press(egui::Key::End);
    for _ in 0..4 {
        harness.key_press(egui::Key::ArrowLeft);
    }
    harness.step();
    click_role(&mut harness, Role::Button, "Emoji einfügen");
    wait_for(&mut harness, "the picker", |h| {
        h.query_by_role_and_label(Role::Button, "grinsendes Gesicht")
            .is_some()
    });
    click_role(&mut harness, Role::Button, "grinsendes Gesicht");
    wait_for(&mut harness, "the emoji", |h| {
        area_text(h, "Über mich") == "Hallo 😀Welt"
    });
    wait_for(&mut harness, "the field to take the keyboard back", |h| {
        crate::app::testkit::focused_label(h).as_deref() == Some("Über mich")
    });
    harness.event(egui::Event::Text("!".into()));
    wait_for(&mut harness, "typed behind it", |h| {
        area_text(h, "Über mich") == "Hallo 😀!Welt"
    });
}

/// GEL-106: the card shows the person's own badges, an operator's once
/// their profile says so.
#[test]
fn the_card_shows_the_own_badges() {
    for operator in [true, false] {
        let _config = TempConfig::new("profile-badges");
        let (route, _) = profile_route(json!({
            "created_at": "2024-03-04T12:00:00Z"
        }));
        let own = format!("/users/{}", LENA);
        let api = FakeApi::start(true, move |method, path, body| {
            if path == own {
                let mut profile = lena();
                profile["operator"] = true.into();
                profile["deactivated"] = false.into();
                profile["can_message"] = false.into();
                profile["can_friend"] = false.into();
                profile["mutual_servers"] = json!({"items": [], "more": 0});
                profile["mutual_friends"] = json!({"items": [], "more": 0});
                return Some(Reply::json(profile));
            }
            let mut reply = route(method, path, body)?;
            if path == "/auth/session" {
                reply.body["operator"] = operator.into();
            }
            Some(reply)
        });
        let mut harness = launcher(&api, "/settings/profile");
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for(&mut harness, "the age", |h| {
            h.query_by_role_and_label(
                Role::Image,
                "2 Jahre dabei: Das Konto ist mindestens 2 Jahre alt.",
            )
            .is_some()
        });
        wait_until_idle(&mut harness);
        assert_eq!(
            harness
                .query_by_role_and_label(Role::Image, "Betreiber: Betreibt Gelabber für euch.")
                .is_some(),
            operator
        );
    }
}

const NOW: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
const EARLIER: [&str; 2] = [
    "1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d",
    "2b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d",
];

fn avatar_url(file: &str) -> String {
    format!("/api/avatars/{}/{file}", LENA)
}

/// Lena's picture is `NOW`, with `EARLIER` before it, newest first, as
/// the GEL-332 routes keep them.
fn recent_api(earlier: &[&str]) -> FakeApi {
    let user = Arc::new(Mutex::new(lena()));
    user.lock()["avatar_url"] = avatar_url(NOW).into();
    let list: Arc<Mutex<Vec<String>>> =
        Arc::new(Mutex::new(earlier.iter().map(|f| f.to_string()).collect()));
    FakeApi::start(true, move |method, path, _| {
        let recent = |list: &[String]| {
            Reply::json(Value::Array(
                list.iter()
                    .map(|f| {
                        json!({
                            "file": f, "url": avatar_url(f),
                            "replaced_at": "2026-12-01T10:00:00Z"
                        })
                    })
                    .collect(),
            ))
        };
        match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": user.lock().clone(), "csrf_token": "csrf", "operator": false
            }))),
            ("GET", "/me") => Some(Reply::json(user.lock().clone())),
            ("GET", "/me/avatars") => Some(recent(&list.lock())),
            ("PUT", p) => {
                let file = p.strip_prefix("/me/avatar/")?;
                let mut list = list.lock();
                let at = list.iter().position(|f| f == file)?;
                list.remove(at);
                let mut current = user.lock();
                let before = current["avatar_url"]
                    .as_str()?
                    .rsplit('/')
                    .next()?
                    .to_owned();
                list.insert(0, before);
                current["avatar_url"] = avatar_url(file).into();
                Some(Reply::json(current.clone()))
            }
            ("DELETE", p) => {
                let file = p.strip_prefix("/me/avatars/")?;
                list.lock().retain(|f| f != file);
                Some(Reply::status(204, Value::Null))
            }
            _ => None,
        }
    })
}

const RECENT: &str = "Frühere Bilder";

/// The menu of the picture, open.
fn picture_menu(harness: &mut Harness<'_>) {
    wait_for(harness, "the page", |h| {
        h.query_by_label("Bild ändern").is_some()
    });
    wait_until_idle(harness);
    click(harness, "Bild ändern");
    wait_for(harness, "the menu", |h| {
        h.query_by_label("Bild hochladen").is_some()
    });
    wait_until_idle(harness);
}

/// GEL-332: the earlier pictures are in the picture's menu; without any
/// it does not name them.
#[test]
fn earlier_pictures_show_once_there_are_some() {
    for (earlier, shown) in [(&EARLIER[..], true), (&[], false)] {
        let _config = TempConfig::new("recent-avatars-shown");
        let api = recent_api(earlier);
        let mut harness = launcher(&api, "/settings/profile");
        picture_menu(&mut harness);
        assert!(api.saw("GET /me/avatars"));
        for label in [
            RECENT,
            "Früheres Bild 1 verwenden",
            "Früheres Bild 2 verwenden",
            "Früheres Bild 2 entfernen",
        ] {
            assert_eq!(harness.query_by_label(label).is_some(), shown, "{label}");
        }
        assert!(
            harness
                .query_by_label("Früheres Bild 3 verwenden")
                .is_none()
        );
    }
}

/// GEL-332: a click on an earlier picture shows it on the card, saving
/// makes it the current one again, and the one it replaced joins the earlier ones.
#[test]
fn an_earlier_picture_becomes_the_current_one() {
    let _config = TempConfig::new("recent-avatars-use");
    let api = recent_api(&EARLIER);
    let client = gelabber_client::Client::new(&api.origin).expect("client");
    let watched = client.clone();
    let mut harness = crate::app::testkit::launcher_with(&api, client, "/settings/profile");
    picture_menu(&mut harness);
    click(&mut harness, "Früheres Bild 2 verwenden");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label(RECENT).is_none(), "the menu closes");
    assert!(!api.saw(&format!("PUT /me/avatar/{}", EARLIER[1])));
    save(&mut harness);
    assert!(api.saw(&format!("PUT /me/avatar/{}", EARLIER[1])));
    let current = watched.with_state(|s| s.me().and_then(|u| u.avatar_url.clone()));
    assert_eq!(current, Some(avatar_url(EARLIER[1])));
    let listed = || {
        watched.with_state(|s| {
            s.recent_avatars
                .iter()
                .flatten()
                .map(|a| a.file.to_string())
                .collect::<Vec<_>>()
        })
    };
    wait_for(&mut harness, "the list read again", |_| {
        listed() == [NOW, EARLIER[0]]
    });
}

/// GEL-332: the button at an earlier picture deletes it at once, and it
/// leaves the menu; the current picture stays.
#[test]
fn removing_an_earlier_picture_drops_it() {
    let _config = TempConfig::new("recent-avatars-remove");
    let api = recent_api(&EARLIER);
    let mut harness = launcher(&api, "/settings/profile");
    picture_menu(&mut harness);
    click(&mut harness, "Früheres Bild 1 entfernen");
    wait_for(&mut harness, "one earlier picture left", |h| {
        h.query_by_label("Früheres Bild 2 entfernen").is_none()
    });
    assert!(api.saw(&format!("DELETE /me/avatars/{}", EARLIER[0])));
    assert!(
        harness
            .query_by_label("Früheres Bild 1 entfernen")
            .is_some()
    );
    assert!(!api.saw(&format!("DELETE /me/avatars/{}", EARLIER[1])));
    assert!(!api.saw("PATCH /me"));
}

/// "Profilkarte" became part of "Profil" (GEL-101): its old address
/// opens the one page, which holds the name and the card's fields.
#[test]
fn the_old_card_address_opens_the_profile() {
    let _config = TempConfig::new("profilkarte-alias");
    let api = FakeApi::start(true, |_, _, _| None);
    let mut harness = launcher(&api, "/settings/profilkarte");
    wait_for_path(&mut harness, "/settings/profile");
    wait_for(&mut harness, "name and card on one page", |h| {
        h.query_by_label("Name").is_some()
            && h.query_by_label(BANNER).is_some()
            && h.query_by_label("Pronomen").is_some()
    });
    assert!(
        harness.query_by_label("Profilkarte").is_none(),
        "no separate area in the navigation"
    );
}

/// Removing the picture waits for "Speichern" as every other change on
/// the page does; "Verwerfen" brings it back.
#[test]
fn removing_the_picture_waits_for_the_save() {
    let _config = TempConfig::new("avatar-link-removal");
    let (api, patches) = profile_api(json!({
        "avatar_url": "https://cdn.example/lena.png"
    }));
    let mut harness = launcher(&api, "/settings/profile");
    picture_menu(&mut harness);
    click(&mut harness, "Entfernen");
    wait_for(&mut harness, "no picture", |h| {
        h.query_by_label(PICTURE).is_some()
    });
    assert!(patches.lock().is_empty());
    click(&mut harness, "Verwerfen");
    picture_menu(&mut harness);
    click(&mut harness, "Entfernen");
    save(&mut harness);
    assert_eq!(*patches.lock(), [json!({ "avatar_url": "" })]);
}

/// "Von Webadresse" takes only an address of a picture, shows it on the
/// card and saves it with the page.
#[test]
fn a_picture_from_a_web_address_is_saved_with_the_page() {
    let _config = TempConfig::new("avatar-address");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label(PICTURE).is_some()
    });
    wait_until_idle(&mut harness);
    click(&mut harness, PICTURE);
    wait_for(&mut harness, "the menu", |h| {
        h.query_by_label("Von Webadresse").is_some()
    });
    wait_until_idle(&mut harness);
    click(&mut harness, "Von Webadresse");
    const ADDRESS: &str = "Webadresse des Bildes";
    wait_for(&mut harness, "the dialog", |h| {
        h.query_all_by_label(ADDRESS).next().is_some()
    });
    type_into(&mut harness, ADDRESS, "http:");
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "why not", |h| {
        input(h, ADDRESS)
            .accesskit_node()
            .description()
            .is_some_and(|why| why.contains("https"))
    });
    type_into(&mut harness, ADDRESS, "//127.0.0.1:9/lena.png");
    // "http:" is refused for its missing "s", typed at the start.
    harness.key_press(egui::Key::Home);
    for _ in 0..4 {
        harness.key_press(egui::Key::ArrowRight);
    }
    harness.event(egui::Event::Text("s".into()));
    harness.run_steps(2);
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "the picture", |h| {
        h.query_by_label("Bild ändern").is_some()
    });
    save(&mut harness);
    assert_eq!(
        *patches.lock(),
        [json!({ "avatar_url": "https://127.0.0.1:9/lena.png" })]
    );
}

/// Takes `option` from the list `name`.
fn choose(harness: &mut Harness<'_>, name: &str, option: &str) {
    click_role(harness, Role::ComboBox, name);
    click_role(harness, Role::ListBoxOption, option);
}

/// GEL-82: "Schrift des Namens" and "Farbe des Namens" wait for the
/// save bar like the other fields; the preview shows the name in them;
/// "Standard" and "Keine" clear both.
#[test]
fn the_name_style_saves_and_clears() {
    let _config = TempConfig::new("profile-name-style");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile#look");
    harness.set_size(egui::vec2(1280.0, 2400.0));
    wait_for(&mut harness, "the page", |h| {
        h.query_by_role_and_label(Role::ComboBox, "Schrift des Namens")
            .is_some()
    });
    choose(&mut harness, "Schrift des Namens", "Kursiv");
    click_role(&mut harness, Role::RadioButton, "Türkis");
    assert!(patches.lock().is_empty(), "they wait for the save bar");
    save(&mut harness);
    assert_eq!(
        *patches.lock(),
        vec![json!({ "name_font": "italic", "name_color": "teal" })]
    );
    choose(&mut harness, "Schrift des Namens", "Standard");
    click_role(&mut harness, Role::RadioButton, "Keine");
    save(&mut harness);
    assert_eq!(patches.lock().len(), 2);
    assert_eq!(
        patches.lock()[1],
        json!({ "name_font": "", "name_color": "" })
    );
}

/// GEL-335: "Effekt", "Kartenrahmen" and "Karte einfärben" wait for the
/// save bar; an effect of a newer server shows as none and is not sent.
#[test]
fn the_look_of_the_card_saves_and_keeps_an_unknown_effect() {
    let _config = TempConfig::new("profile-card-look");
    let (api, patches) = profile_api(json!({ "profile_effect": "fireworks" }));
    let mut harness = launcher(&api, "/settings/profile#look");
    harness.set_size(egui::vec2(1280.0, 2400.0));
    wait_for(&mut harness, "the page", |h| {
        h.query_by_role_and_label(Role::ComboBox, "Kartenrahmen")
            .is_some()
    });
    assert!(crate::screens::auth::tests::painted(
        &harness,
        "Wähle zuerst eine Akzentfarbe."
    ));
    choose(&mut harness, "Kartenrahmen", "Doppellinie");
    // Without an accent colour there is nothing to tint it with.
    let tint = harness.get_by_role_and_label(Role::Switch, "Karte einfärben");
    assert!(tint.accesskit_node().is_disabled());
    assert!(patches.lock().is_empty(), "they wait for the save bar");
    save(&mut harness);
    assert_eq!(*patches.lock(), vec![json!({ "card_frame": "double" })]);
    choose(&mut harness, "Effekt", "Schimmer");
    save(&mut harness);
    assert_eq!(patches.lock().len(), 2);
    assert_eq!(patches.lock()[1], json!({ "profile_effect": "shimmer" }));
}

/// Name and card fields wait for the one save bar and go in one PATCH.
#[test]
fn name_and_card_fields_save_together() {
    let _config = TempConfig::new("profile-save-together");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Name").is_some()
    });
    type_into(&mut harness, "Name", "a");
    type_into(&mut harness, "Pronomen", "sie/ihr");
    assert!(patches.lock().is_empty(), "text waits for the save bar");
    // The save bar appears with its button.
    save(&mut harness);
    assert_eq!(
        *patches.lock(),
        vec![json!({ "name": "Lenaa", "pronouns": "sie/ihr" })]
    );
}

fn path(harness: &mut Harness<'_>) -> String {
    harness.state_mut().app().expect("app").nav().route().path()
}

/// GEL-326: another settings area asks first while the profile has
/// changes; "no" keeps the page and what was typed, "yes" goes there.
#[test]
fn another_area_asks_before_dropping_a_changed_name() {
    let _config = TempConfig::new("profile-leave-asks");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Name").is_some()
    });
    type_into(&mut harness, "Name", " Marie");
    wait_for(&mut harness, "the save bar", |h| {
        h.query_by_label("Speichern").is_some()
    });
    click_role(&mut harness, Role::Link, "Anmeldung & Sicherheit");
    wait_for(&mut harness, "the question", |h| {
        h.query_by_label("Ungespeicherte Änderungen verwerfen?")
            .is_some()
    });
    assert_eq!(path(&mut harness), "/settings/profile");

    controls::answer_for_test(&harness.ctx.clone(), "card-leave", false);
    wait_until_idle(&mut harness);
    assert_eq!(path(&mut harness), "/settings/profile");
    assert_eq!(value(&harness, "Name"), "Lena Marie");
    assert!(harness.query_by_label("Speichern").is_some());

    click_role(&mut harness, Role::Link, "Anmeldung & Sicherheit");
    wait_for(&mut harness, "the question again", |h| {
        h.query_by_label("Ungespeicherte Änderungen verwerfen?")
            .is_some()
    });
    controls::answer_for_test(&harness.ctx.clone(), "card-leave", true);
    wait_for_path(&mut harness, "/settings/security");
    assert!(patches.lock().is_empty(), "nothing was saved");
}

/// The profile with a changed name that is not saved.
fn changed_profile(api: &FakeApi) -> Harness<'static> {
    let mut harness = launcher(api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Name").is_some()
    });
    type_into(&mut harness, "Name", " Marie");
    wait_for(&mut harness, "the save bar", |h| {
        h.query_by_label("Speichern").is_some()
    });
    harness
}

/// GEL-210: once the changed profile was left another way, as through
/// the rail, no question holds up the ways into the settings or to the
/// call: only the settings page would show it.
#[test]
fn a_profile_left_with_changes_holds_up_no_other_way() {
    use crate::app::testkit::{HOME, wait_for_label, wait_until_idle, workspace};
    use crate::screens::shell::overlays::{
        notify::Target,
        open_notifications,
        shortcut_sheet::{Row, press},
    };
    type H = Harness<'static>;
    // What it is called, the click or key, and where it leads.
    type Way<'a> = (&'a str, fn(&mut H), &'a str);
    const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
    let server = format!("/s/{HOME}");
    let voice = format!("{server}/c/{VOICE}");
    let ways: [Way<'_>; 4] = [
        (
            "gear",
            |h| click_role(h, Role::Button, "Einstellungen"),
            "/settings/profile",
        ),
        (
            "settings-key",
            |h| press(h, Row::Settings, 0),
            "/settings/profile",
        ),
        (
            "call-key",
            |h| {
                let call = h.state_mut().app().expect("app").call().clone();
                call.set_state(gelabber_call::CallState {
                    status: gelabber_call::CallStatus::Connected,
                    server: HOME.parse().ok(),
                    channel: VOICE.parse().ok(),
                    ..Default::default()
                });
                press(h, Row::CallChannel, 0);
            },
            &voice,
        ),
        (
            "dialog-link",
            |h| {
                let id = HOME.parse().expect("id");
                open_notifications(&h.ctx.clone(), Target::server(id, "Wohnzimmer"));
                click(h, "Mehr");
                let link = "Alle Benachrichtigungseinstellungen";
                wait_for_label(h, link);
                h.get_by_label(link).scroll_to_me();
                wait_until_idle(h);
                click(h, link);
            },
            "/settings/notifications",
        ),
    ];
    for (name, go, to) in ways {
        let _config = TempConfig::new(&format!("profile-left-{name}"));
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = changed_profile(&api);
        harness.state_mut().app().expect("app").navigate(&server);
        wait_for_path(&mut harness, &server);
        wait_until_idle(&mut harness);
        go(&mut harness);
        wait_for_path(&mut harness, to);
        if to == "/settings/profile" {
            wait_for(&mut harness, "the draft", |h| {
                h.query_by_label("Name").is_some()
            });
            assert_eq!(value(&harness, "Name"), "Lena Marie", "{name}");
        }
    }
}

/// GEL-210: the gear on the changed profile leads to the profile, the
/// area open last, so there is nothing to discard.
#[test]
fn the_gear_on_a_changed_profile_asks_nothing() {
    let _config = TempConfig::new("profile-gear-stays");
    let (api, _) = profile_api(json!({}));
    let mut harness = changed_profile(&api);
    click_role(&mut harness, Role::Button, "Einstellungen");
    wait_until_idle(&mut harness);
    assert!(
        harness
            .query_by_label("Ungespeicherte Änderungen verwerfen?")
            .is_none()
    );
    assert_eq!(path(&mut harness), "/settings/profile");
    assert_eq!(value(&harness, "Name"), "Lena Marie");
}

/// GEL-326: "Verwerfen" puts the card back to what is saved, and the save bar goes.
#[test]
fn verwerfen_restores_the_saved_card() {
    let _config = TempConfig::new("profile-discard");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Name").is_some()
    });
    type_into(&mut harness, "Name", " Marie");
    type_into(&mut harness, "Pronomen", "sie/ihr");
    wait_for(&mut harness, "the save bar", |h| {
        h.query_by_label("Speichern").is_some()
    });
    click(&mut harness, "Verwerfen");
    wait_for(&mut harness, "the save bar to go", |h| {
        h.query_by_label("Speichern").is_none()
    });
    assert_eq!(value(&harness, "Name"), "Lena");
    assert_eq!(value(&harness, "Pronomen"), "");
    assert_eq!(path(&mut harness), "/settings/profile");
    assert!(patches.lock().is_empty(), "nothing was saved");
}

/// GEL-111: the status goes as one unit with its emoji (none here) and
/// the end picked under "Status entfernen", an hour from now.
#[test]
fn the_status_saves_with_the_end_picked() {
    let _config = TempConfig::new("profile-status-end");
    let (api, patches) = profile_api(json!({"status_until": null}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Statustext").is_some()
    });
    harness.get_by_role_and_label(Role::Button, "Status-Emoji wählen");
    type_into(&mut harness, "Statustext", "Im Zug");
    harness
        .get_by_role_and_label(Role::ComboBox, "Status entfernen")
        .scroll_to_me();
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::ComboBox, "Status entfernen");
    click_role(&mut harness, Role::ListBoxOption, "1 Std.");
    let before = chrono::Utc::now();
    save(&mut harness);
    let after = chrono::Utc::now();
    let sent = patches.lock()[0].clone();
    assert_eq!(sent["status_text"], "Im Zug");
    assert_eq!(sent["status_emoji"], "");
    let until: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(sent["status_until"].clone()).expect("an end");
    let hour = chrono::Duration::hours(1);
    assert!(
        until >= before - chrono::Duration::seconds(5) + hour && until <= after + hour,
        "{until}"
    );
}

/// GEL-111: a status that ends while the page is open is no edit: no
/// save bar comes up, and saving the pronouns sends the pronouns alone.
#[test]
fn a_status_that_ends_while_the_page_is_open_is_not_sent() {
    let _config = TempConfig::new("profile-status-ends");
    let until = chrono::Utc::now() + chrono::Duration::hours(30);
    let (route, patches) = profile_route(json!({
        "status_text": "Im Zug", "status_emoji": "🚆", "status_until": until,
    }));
    let api = FakeApi::with_gateway(true, route);
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the status", |h| {
        h.query_by_label("Statustext").is_some() && value(h, "Statustext") == "Im Zug"
    });
    // An answer still on its way would bring the old status back.
    wait_until_idle(&mut harness);
    let me = lena();
    api.gateway.push(json!({"op": "pf", "u": null, "p": {
        "user_id": me["id"], "name": "Lena", "username": "lena", "avatar_url": null,
        "status_text": null, "status_emoji": null, "accent_color": null,
        "avatar_decoration": null
    }}));
    wait_for(&mut harness, "the ended status to go", |h| {
        value(h, "Statustext").is_empty()
    });
    assert!(harness.query_by_label("Speichern").is_none(), "no save bar");
    type_into(&mut harness, "Pronomen", "sie/ihr");
    save(&mut harness);
    assert_eq!(*patches.lock(), vec![json!({"pronouns": "sie/ihr"})]);
}

/// GEL-269: the username goes along only when it changed, as the server
/// reads it.
#[test]
fn the_username_is_sent_when_it_changed() {
    let _config = TempConfig::new("profile-username");
    let (api, patches) = profile_api(json!({}));
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label("Benutzername").is_some()
    });
    type_into(&mut harness, "Benutzername", "_87");
    save(&mut harness);
    type_into(&mut harness, "Name", "a");
    save(&mut harness);
    assert_eq!(patches.lock().len(), 2);
    assert_eq!(
        *patches.lock(),
        vec![json!({ "username": "lena_87" }), json!({ "name": "Lenaa" })]
    );
}

/// GEL-269: a taken username and the limit on changes are said at the
/// field, the limit with when it goes again.
#[test]
fn a_refused_username_is_said_at_the_field() {
    let taken = json!({
        "error": "validation_failed", "message": "x", "fields": {"username": "taken"}
    });
    let limit = json!({
        "error": "username_change_limit", "message": "x", "retry_after": 3 * 86400
    });
    for (status, body, text) in [
        (422, taken, "Dieser Benutzername ist vergeben."),
        (
            409,
            limit,
            "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert. Wieder möglich in 3 Tagen.",
        ),
    ] {
        let _config = TempConfig::new("profile-username-refused");
        let api = FakeApi::start(true, move |method, path, _| {
            ((method, path) == ("PATCH", "/me")).then(|| Reply::status(status, body.clone()))
        });
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Benutzername").is_some()
        });
        type_into(&mut harness, "Benutzername", "2");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for(&mut harness, text, |h| {
            input(h, "Benutzername")
                .accesskit_node()
                .description()
                .is_some_and(|d| d.contains(text))
        });
    }
}

const FILMCLUB: &str = "00000000-0000-4000-8000-0000000000d1";
const TAG: &str = "Server-Tag";
const FILM: &str = "🎬 FILM (Filmclub)";

/// What the select shows, once it is drawn.
fn chosen(h: &Harness<'_>) -> Option<String> {
    h.query_all_by_role_and_label(Role::ComboBox, TAG)
        .next()?
        .accesskit_node()
        .value()
}

fn choices(server: Option<&str>, shown: bool) -> Value {
    let film = json!({"server_id": FILMCLUB, "name": "Filmclub", "icon_url": null,
        "text": "FILM", "emoji": "🎬"});
    json!({"server_id": server, "tags": if shown { json!([film]) } else { json!([]) }})
}

/// Profil with `kept` as the server's `/me/server-tag` (null: 404, as
/// while the directory is off); its writes, the first refused, go to `puts`.
fn tagged(kept: Value, puts: Arc<Mutex<Vec<String>>>) -> (FakeApi, Harness<'static>) {
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/me/server-tag") if !kept.is_null() => Some(Reply::json(kept.clone())),
        ("PUT", "/me/server-tag") => {
            let mut puts = puts.lock();
            puts.push(body.to_owned());
            Some(match puts.len() {
                1 => Reply::error(500, "internal"),
                _ => Reply::json(choices(Some(FILMCLUB), true)),
            })
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, "/settings/profile#look");
    // The whole page: a row out of view takes no click.
    harness.set_size(egui::vec2(1280.0, 2400.0));
    wait_for(&mut harness, "the choice read", |_| {
        api.saw("GET /me/server-tag")
    });
    wait_until_idle(&mut harness);
    (api, harness)
}

/// GEL-98: nobody wears a tag at first; a chosen one shows on the card
/// and is saved with the page, and a refused save says so and keeps it to
/// try again.
#[test]
fn a_tag_is_chosen_and_saved_with_the_page() {
    let _config = TempConfig::new("settings-server-tag");
    let puts: Arc<Mutex<Vec<String>>> = Arc::default();
    let (_api, mut harness) = tagged(choices(None, true), puts.clone());
    assert_eq!(chosen(&harness).as_deref(), Some("Kein Tag"));
    click_role(&mut harness, Role::ComboBox, TAG);
    click_role(&mut harness, Role::ListBoxOption, FILM);
    wait_until_idle(&mut harness);
    assert!(puts.lock().is_empty());
    click_role(&mut harness, Role::Button, "Speichern");
    wait_for(&mut harness, "the note", |h| {
        h.query_by_role_and_label(Role::Alert, "Nicht gespeichert. Versuche es noch einmal.")
            .is_some()
    });
    wait_until_idle(&mut harness);
    assert_eq!(chosen(&harness).as_deref(), Some(FILM));
    save(&mut harness);
    assert_eq!(chosen(&harness).as_deref(), Some(FILM));
    let body = json!({"server_id": FILMCLUB}).to_string();
    assert_eq!(*puts.lock(), [body.clone(), body]);
}

/// A chosen tag that does not show keeps the choice, with the reason;
/// without any tag, and while the directory is off, there is nothing
/// to choose.
#[test]
fn the_choice_shows_only_where_there_is_one() {
    for (kept, shown) in [
        (
            choices(Some(FILMCLUB), false),
            Some("Zurzeit nicht sichtbar"),
        ),
        (choices(None, false), None),
        (Value::Null, None),
    ] {
        let _config = TempConfig::new("settings-server-tag-shown");
        let (_api, harness) = tagged(kept, Arc::default());
        assert_eq!(chosen(&harness).as_deref(), shown);
    }
}
/// Chosen on another device, the account's own profile frame reads the
/// choice again.
#[test]
fn a_choice_made_elsewhere_is_read_again() {
    let _config = TempConfig::new("settings-server-tag-pf");
    let kept = Arc::new(Mutex::new(choices(None, true)));
    let served = kept.clone();
    let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
        ("GET", "/me/server-tag") => Some(Reply::json(served.lock().clone())),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, "/settings/profile#look");
    wait_for(&mut harness, "the choice", |h| {
        chosen(h).as_deref() == Some("Kein Tag")
    });
    wait_until_idle(&mut harness);
    *kept.lock() = choices(Some(FILMCLUB), true);
    api.gateway.push(json!({"op": "pf", "u": null, "p": {
        "user_id": LENA, "name": "Lena", "username": "lena", "avatar_url": null,
        "status_text": null, "accent_color": null, "avatar_decoration": null
    }}));
    wait_for(&mut harness, "the choice read again", |h| {
        chosen(h).as_deref() == Some(FILM)
    });
}

/// Picture and texts go one after the other; what a refused text holds
/// up stays on the card, and the picture that was saved is not sent
/// again.
#[test]
fn a_refused_text_keeps_the_rest_of_the_save() {
    let taken = json!({
        "error": "validation_failed", "message": "x", "fields": {"username": "taken"}
    });
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    let config = TempConfig::new("profile-save-order");
    let api = FakeApi::start(true, move |method, path, _| {
        if !matches!(method, "PUT" | "PATCH") {
            return None;
        }
        log.lock().push(format!("{method} {path}"));
        let mut user = lena();
        user["avatar_url"] = "/api/avatars/neu.jpg".into();
        match path {
            "/me/avatar" => Some(Reply::json(user)),
            "/me" if log.lock().len() == 2 => Some(Reply::status(422, taken.clone())),
            "/me" => {
                user["username"] = "lena2".into();
                Some(Reply::json(user))
            }
            _ => None,
        }
    });
    let mut harness = launcher(&api, "/settings/profile");
    wait_for(&mut harness, "the page", |h| {
        h.query_by_label(PICTURE).is_some()
    });
    let file = config.dir.join("square.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 40, 160, 255]))
        .save(&file)
        .expect("png");
    drop_picture(&mut harness, file);
    wait_for(&mut harness, "the crop dialog", crop_open);
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "the picture", |h| {
        h.query_by_label("Bild ändern").is_some()
    });
    // The closing dialog gives the focus back, away from what is typed.
    wait_until_idle(&mut harness);
    type_into(&mut harness, "Benutzername", "2");
    wait_until_idle(&mut harness);
    assert_eq!(value(&harness, "Benutzername"), "lena2");
    click_role(&mut harness, Role::Button, "Speichern");
    wait_for(&mut harness, "the refusal", |h| {
        input(h, "Benutzername")
            .accesskit_node()
            .description()
            .is_some_and(|why| why.contains("vergeben"))
    });
    assert_eq!(value(&harness, "Benutzername"), "lena2");
    assert_eq!(*asked.lock(), ["PUT /me/avatar", "PATCH /me"]);
    save(&mut harness);
    assert_eq!(asked.lock()[2..], ["PATCH /me"]);
}
