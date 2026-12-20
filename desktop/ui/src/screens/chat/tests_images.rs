//! Pictures and files of a message in the running app (GEL-132), against
//! the stand-in API: what the menu offers for them, copying a picture and a
//! file's address, and the viewer with its sender and "Zur Nachricht
//! springen".

use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::open_testing::Recording;
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const PHOTO: &str = "00000000-0000-4000-8000-0000000003f1";
const PLAN: &str = "00000000-0000-4000-8000-0000000003f2";
const SIZE: [u32; 2] = [300, 200];

/// #allgemein holds one message of Jonas with a photo and a PDF.
fn open(api: &FakeApi) -> Harness {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "strand.png vergrößern");
    wait_until_idle(&mut harness);
    harness
}

fn api() -> FakeApi {
    let photo: Value = json!({
        "id": PHOTO, "filename": "strand.png", "content_type": "image/png", "size": 2048,
        "width": SIZE[0], "height": SIZE[1],
    });
    let plan = json!({
        "id": PLAN, "filename": "plan.pdf", "content_type": "application/pdf", "size": 2048,
    });
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(SIZE[0], SIZE[1], image::Rgba([9, 8, 7, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("png");
    FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(json!({
            "messages": [{
                "id": "00000000-0000-4000-8000-000000000101",
                "channel_id": ALLGEMEIN,
                "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas",
                           "avatar_url": null},
                "content": "Vom Wochenende",
                "created_at": "2025-11-05T16:21:00Z", "edited_at": null,
                "revision": 0, "created_order": 1,
                "attachments": [photo, plan],
            }],
            "has_more": false
        }))),
        ("GET", p) if p.starts_with(&format!("/attachments/{PHOTO}")) => {
            Some(Reply::file(png.clone()))
        }
        _ => workspace(method, path),
    })
}

fn copied<T: Clone + Send + Sync + 'static>(harness: &Harness) -> Option<T> {
    harness.ctx.data(|d| d.get_temp(egui::Id::unique("copied")))
}

/// Keeps what was copied for [`copied`] instead of the system clipboard.
fn record_copies(ctx: &egui::Context) {
    super::clipboard::set_copier(ctx, |ctx, text| {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), text.to_owned()));
        true
    });
    super::clipboard::set_image_copier(ctx, |ctx, image| {
        let size: [u32; 2] = image.dimensions().into();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), size));
        true
    });
}

/// A right click on a picture: the message's menu with the picture's
/// entries before the message's, which do what they say.
#[test]
fn a_right_click_on_a_picture_copies_it_its_link_and_opens_the_original() {
    let _config = TempConfig::new("images-menu");
    let opened = Recording::start();
    let api = api();
    let address = format!("{}/api/attachments/{PHOTO}", api.origin);
    let mut harness = open(&api);
    record_copies(&harness.ctx);
    let menu = |harness: &mut Harness| {
        harness
            .get_by_label("strand.png vergrößern")
            .click_secondary();
        wait_for_label(harness, "Bild kopieren");
    };

    menu(&mut harness);
    let top = |label: &str| harness.get_by_label(label).rect().top();
    let entries = [
        "Bild kopieren",
        "Link kopieren",
        "Original öffnen",
        "Bild speichern",
        "Text kopieren",
        "Nachrichtenlink kopieren",
    ];
    assert!(entries.map(top).is_sorted(), "{:?}", entries.map(top));

    click(&mut harness, "Bild kopieren");
    wait_for_label(&mut harness, "Bild kopiert.");
    assert_eq!(copied(&harness), Some(SIZE));

    menu(&mut harness);
    click(&mut harness, "Link kopieren");
    wait_for_label(&mut harness, "Link kopiert.");
    assert_eq!(copied(&harness), Some(address.clone()));

    menu(&mut harness);
    click(&mut harness, "Original öffnen");
    wait_for(&mut harness, "the browser", |_| {
        opened.opened() == [address.as_str()]
    });
}

/// A file that is no picture has its address and "Speichern" alone.
#[test]
fn a_right_click_on_a_file_offers_its_link_and_saving() {
    let _config = TempConfig::new("images-file-menu");
    let api = api();
    let mut harness = open(&api);
    record_copies(&harness.ctx);
    harness
        .get_by_role_and_label(Role::Link, "plan.pdf 2 KB")
        .click_secondary();
    wait_for_label(&mut harness, "Speichern");
    assert!(harness.query_by_label("Bild kopieren").is_none());
    assert!(harness.query_by_label("Original öffnen").is_none());
    click(&mut harness, "Link kopieren");
    wait_for_label(&mut harness, "Link kopiert.");
    assert_eq!(
        copied(&harness),
        Some(format!("{}/api/attachments/{PLAN}", api.origin))
    );
}

/// The viewer says who sent the picture, copies it and its address, says
/// so when the clipboard takes no picture, and closes for the message.
#[test]
fn the_viewer_names_the_sender_copies_and_jumps_to_the_message() {
    static CLIPBOARD: AtomicBool = AtomicBool::new(false);
    let _config = TempConfig::new("images-viewer");
    let api = api();
    let mut harness = open(&api);
    record_copies(&harness.ctx);
    super::clipboard::set_image_copier(&harness.ctx, |_, _| CLIPBOARD.load(Ordering::SeqCst));
    click(&mut harness, "strand.png vergrößern");
    wait_for(&mut harness, "the sender", |h| {
        h.query_by_label_contains("Jonas, ").is_some()
    });

    click_role(&mut harness, Role::Button, "Bild kopieren");
    wait_for_label(&mut harness, "Das Bild konnte nicht kopiert werden.");
    CLIPBOARD.store(true, Ordering::SeqCst);
    click_role(&mut harness, Role::Button, "Bild kopieren");
    wait_for_label(&mut harness, "Bild kopiert.");
    click_role(&mut harness, Role::Button, "Link kopieren");
    wait_for_label(&mut harness, "Link kopiert.");
    assert_eq!(
        copied(&harness),
        Some(format!("{}/api/attachments/{PHOTO}", api.origin))
    );

    click_role(&mut harness, Role::Button, "Zur Nachricht springen");
    wait_for(&mut harness, "the viewer closed", |h| {
        h.query_by_label("Zur Nachricht springen").is_none()
    });
    wait_for_label(&mut harness, "Vom Wochenende");
}

/// The viewer's picture's width in points.
fn picture_width(h: &egui_kittest::Harness<'_, Launcher>) -> Option<f32> {
    let node = h.query_by_role_and_label(Role::Image, "strand.png")?;
    Some(node.rect().width())
}

/// GEL-259: + zooms the picture in the viewer; with Strg it is the
/// window's text size, and the picture keeps its zoom.
#[test]
fn strg_plus_in_the_viewer_is_the_text_size_not_the_pictures_zoom() {
    let _config = TempConfig::new("images-viewer-text-size");
    let api = api();
    let mut harness = open(&api);
    click(&mut harness, "strand.png vergrößern");
    wait_for(&mut harness, "the picture", |h| picture_width(h).is_some());
    let fitted = picture_width(&harness).expect("the picture");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Plus);
    harness.run_steps(3);
    assert_eq!(harness.ctx.zoom_factor(), 1.125);
    let shown = picture_width(&harness).expect("the picture");
    assert!((shown - fitted).abs() < 0.5, "{fitted} → {shown}");
    harness.key_press(egui::Key::Plus);
    harness.run_steps(3);
    let zoomed = picture_width(&harness).expect("the picture");
    assert!(zoomed > fitted * 1.2, "{fitted} → {zoomed}");
    assert_eq!(harness.ctx.zoom_factor(), 1.125);
}
