//! "Öffnen" on video rows (GEL-271): the file comes into the media cache,
//! its progress on the row, and opens in the system's program for it. The
//! call has no video decoder here, as in a build without the media core,
//! so the video's row is a download whatever the machine builds.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use gelabber_call::fakes::{FakeSpeakers, FakeVideoDecoders};
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click_role, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::open_testing::Recording;
use crate::platform::paths::testing::TempConfig;

type App = egui_kittest::Harness<'static, crate::setup::Launcher>;

const OPEN: &str = "Öffnen";
const CLIP: Uuid = Uuid::from_u128(0xc1);
const NOTES: Uuid = Uuid::from_u128(0xc2);
const DISGUISED: Uuid = Uuid::from_u128(0xc3);
const VIDEO: &[u8] = b"not really a video, but its bytes";

/// Lena's message with a video, a PDF and a "video" named as a program.
fn history() -> Value {
    let file = |id: Uuid, name: &str, kind: &str| json!({"id": id, "filename": name, "content_type": kind, "size": 2_400_000});
    json!([{
        "id": Uuid::from_u128(1), "channel_id": ALLGEMEIN,
        "author": {"id": LENA, "name": "Lena", "avatar_url": null},
        "content": "", "created_at": "2026-12-01T10:00:00Z", "edited_at": null,
        "revision": 1, "created_order": 1,
        "attachments": [
            file(CLIP, "Urlaub.mp4", "video/mp4"),
            file(NOTES, "Notizen.pdf", "application/pdf"),
            file(DISGUISED, "clip.exe", "video/mp4"),
        ],
        "reactions": [], "mentions": [], "mention_everyone": false, "previews": [],
    }])
}

/// The video's bytes wait while this holds.
#[derive(Default)]
struct Hold {
    held: Mutex<bool>,
    released: Condvar,
}

fn open(name: &str, hold: Arc<Hold>) -> (App, FakeApi, TempConfig) {
    let config = TempConfig::new(name);
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            return Some(Reply::json(
                json!({"messages": history(), "has_more": false}),
            ));
        }
        if path == format!("/attachments/{CLIP}") {
            let mut held = hold.held.lock();
            while *held {
                hold.released.wait(&mut held);
            }
            return Some(Reply::file(VIDEO));
        }
        workspace(method, path)
    });
    let mut app = launcher(&api, "/settings");
    wait_until_idle(&mut app);
    let decoders = Arc::<FakeVideoDecoders>::default();
    decoders.without_media_core();
    let call = app.state_mut().app().expect("app").call().clone();
    call.set_video_devices(Arc::<FakeSpeakers>::default(), decoders);
    let route = format!("/s/{HOME}/c/{ALLGEMEIN}");
    app.state_mut().app().expect("app").navigate(&route);
    wait_for_label(&mut app, "Urlaub.mp4 2,3 MB");
    wait_until_idle(&mut app);
    (app, api, config)
}

/// Only the video's row has "Öffnen", at its end, beside the download that
/// the rest of the row stays; the PDF and a program named as a video are
/// plain downloads.
#[test]
fn a_video_row_offers_open_beside_the_download() {
    let (app, _api, _config) = open("open-row", Arc::default());
    let buttons: Vec<_> = app
        .query_all_by_role_and_label(Role::Button, OPEN)
        .collect();
    assert_eq!(buttons.len(), 1);
    let button = buttons[0].rect();
    let row = app
        .query_by_role_and_label(Role::Link, "Urlaub.mp4 2,3 MB")
        .expect("the video's row")
        .rect();
    assert!(row.contains_rect(button), "{button:?} in {row:?}");
    assert!(button.center().x > row.center().x, "{button:?} in {row:?}");
    for other in ["Notizen.pdf 2,3 MB", "clip.exe 2,3 MB"] {
        assert!(
            app.query_by_role_and_label(Role::Link, other).is_some(),
            "{other}"
        );
    }
}

/// A click fetches the video into the media cache, the row saying so
/// meanwhile, and hands the cached file to the system; the download stays
/// unasked.
#[test]
fn open_fetches_the_video_into_the_cache_and_opens_it() {
    let hold = Arc::new(Hold::default());
    *hold.held.lock() = true;
    let (mut app, api, config) = open("open-click", hold.clone());
    let recording = Recording::start();
    click_role(&mut app, Role::Button, OPEN);
    wait_for(&mut app, "the progress", |h| {
        h.query_by_label("Wird geladen …").is_some()
    });
    *hold.held.lock() = false;
    hold.released.notify_all();
    wait_for(&mut app, "the opener", |_| !recording.opened().is_empty());
    let cached = config
        .dir
        .join("media")
        .join(CLIP.to_string())
        .join("Urlaub.mp4");
    assert_eq!(recording.opened(), vec![cached.display().to_string()]);
    assert_eq!(std::fs::read(&cached).unwrap(), VIDEO);
    wait_for(&mut app, "the row without progress", |h| {
        h.query_by_label("Wird geladen …").is_none()
    });
    assert!(api.asked(&format!("GET /api/attachments/{CLIP}")));
    assert!(!api.asked(&format!("GET /api/attachments/{CLIP}?download=1")));
}

/// The app starts with an empty media cache: what the last run fetched is
/// gone.
#[test]
fn the_app_starts_with_an_empty_media_cache() {
    let config = TempConfig::new("open-start");
    let left = config
        .dir
        .join("media")
        .join(CLIP.to_string())
        .join("Urlaub.mp4");
    std::fs::create_dir_all(left.parent().unwrap()).unwrap();
    std::fs::write(&left, VIDEO).unwrap();
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let _app = launcher(&api, "/");
    assert!(!left.exists());
}
