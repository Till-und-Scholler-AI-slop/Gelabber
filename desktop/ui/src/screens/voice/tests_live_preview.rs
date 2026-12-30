//! GEL-222: the picture of a Live for who has not joined, and the switch of
//! who is live, in the running app against the stand-in API.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::go_live::{
    JONAS, LOUNGE, home_with, hover_person, id, in_lounge, open, person_row, seated,
};
use crate::app::testkit::{FakeApi, HOME, LENA, Reply, click_last, wait_for, wait_until_idle};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const BLUE: [u8; 3] = [0, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];

/// Pixels of the picture under the header, and in the larger places.
const LINE: std::ops::Range<usize> = 1_000..1_250;
const OVERVIEW: std::ops::Range<usize> = 105_000..113_000;
const CARD: std::ops::Range<usize> = 50_000..60_000;

const SWITCH: &str = "Vorschaubild zeigen";
const VISIBLE: &str = "Vorschau sichtbar für Mitglieder";

fn jpeg(color: [u8; 3]) -> Vec<u8> {
    let mut file = Vec::new();
    image::RgbImage::from_pixel(640, 360, image::Rgb(color))
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut file))
        .expect("a picture");
    file
}

/// The stand-in's server, whose picture of Jonas's Live is blue, or the one
/// the test puts in place; none with a status other than 200.
struct Server {
    api: FakeApi,
    status: Arc<AtomicU16>,
    green: Arc<AtomicBool>,
}

fn server() -> Server {
    let status = Arc::new(AtomicU16::new(200));
    let green = Arc::new(AtomicBool::new(false));
    let (now, newer) = (status.clone(), green.clone());
    let api = home_with(
        true,
        Arc::new(AtomicBool::new(true)),
        move |method, path| {
            if method != "GET" || path != picture_path() {
                return None;
            }
            Some(match now.load(Ordering::SeqCst) {
                200 => Reply::file(jpeg(if newer.load(Ordering::SeqCst) {
                    GREEN
                } else {
                    BLUE
                }))
                .header("content-type", "image/jpeg")
                .header("cache-control", "no-store"),
                status => Reply::error(status, "not_found"),
            })
        },
    );
    Server { api, status, green }
}

fn picture_path() -> String {
    format!("/channels/{LOUNGE}/live-preview/{JONAS}")
}

impl Server {
    fn asked(&self) -> usize {
        let request = format!("GET {}", picture_path());
        self.api
            .seen
            .lock()
            .iter()
            .filter(|r| **r == request)
            .count()
    }

    /// Jonas's Live has a newer picture, a green one.
    fn newer(&self, n: u64) {
        self.green.store(true, Ordering::SeqCst);
        self.api
            .gateway
            .push(json!({"op": "lp", "s": HOME, "c": LOUNGE, "u": JONAS, "n": n}));
    }
}

/// How many pixels of the window show `color`.
fn pixels(h: &mut Harness<'_, Launcher>, color: [u8; 3]) -> usize {
    let image = h.render().expect("render");
    let near = |p: &image::Rgba<u8>| (0..3).all(|i| p.0[i].abs_diff(color[i]) < 12);
    image.pixels().filter(|p| near(p)).count()
}

fn wait_for_pixels(
    h: &mut Harness<'static, Launcher>,
    what: &str,
    color: [u8; 3],
    wanted: &std::ops::Range<usize>,
) {
    crate::app::testkit::wait_until(h, what, |h| wanted.contains(&pixels(h, color)));
}

fn go(h: &mut Harness<'static, Launcher>, path: &str) {
    h.state_mut().app().expect("the app").navigate(path);
    wait_until_idle(h);
}

fn card_of_jonas(h: &Harness<'_, Launcher>) -> bool {
    h.query_by_label("Bildschirm von Jonas ansehen").is_some()
}

/// The overview's card shows the picture, then each newer one, and nothing
/// of it once the Live ended: the next Live of the same person without a
/// picture shows the avatar.
#[test]
fn the_overview_shows_the_newest_picture_of_a_live() {
    let _config = TempConfig::new("live-preview-overview");
    let server = server();
    let (mut h, _call) = open(&server.api, JONAS, true);
    go(&mut h, &format!("/s/{HOME}"));
    assert!(card_of_jonas(&h));
    wait_for_pixels(&mut h, "the picture", BLUE, &OVERVIEW);
    assert_eq!(server.asked(), 1, "once for every place");

    server.newer(2);
    wait_for_pixels(&mut h, "the newer picture", GREEN, &OVERVIEW);
    assert_eq!(pixels(&mut h, BLUE), 0);
    assert_eq!(server.asked(), 2);

    server.status.store(404, Ordering::SeqCst);
    seated(&server.api, JONAS, false);
    wait_for(&mut h, "the Live's end", |h| !card_of_jonas(h));
    seated(&server.api, JONAS, true);
    wait_for(&mut h, "the next Live", card_of_jonas);
    wait_until_idle(&mut h);
    assert_eq!(server.asked(), 3);
    assert_eq!(pixels(&mut h, GREEN), 0);
}

/// Resting on the "Live" mark in the channel list shows the whole picture,
/// as the keyboard's focus on the row does; the line under the header has it small.
#[test]
fn the_live_mark_in_the_channel_list_shows_the_picture() {
    let _config = TempConfig::new("live-preview-list");
    let server = server();
    let (mut h, _call) = open(&server.api, JONAS, true);
    h.set_size(egui::vec2(1600.0, 800.0));
    wait_for_pixels(&mut h, "the line's picture", BLUE, &LINE);

    hover_person(&mut h);
    let mark = egui::Id::unique(("voice-person", id(LOUNGE), id(JONAS))).with("live-mark");
    let at = h.ctx.read_response(mark).expect("the mark").rect.center();
    assert!(person_row(&h).expect("the row").contains(at));
    h.hover_at(at);
    wait_for_pixels(&mut h, "the card", BLUE, &CARD);
    h.hover_at(egui::pos2(900.0, 400.0));
    wait_for_pixels(&mut h, "no card", BLUE, &LINE);

    let person = egui::Id::unique(("voice-person", id(LOUNGE), id(JONAS)));
    h.ctx.memory_mut(|m| m.request_focus(person));
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    wait_for_pixels(&mut h, "the card at the focus", BLUE, &CARD);
    assert_eq!(server.asked(), 1);
}

/// A Live without a picture looks as before, and is not asked for again.
#[test]
fn a_live_without_a_picture_keeps_the_avatar_and_the_tooltip() {
    let _config = TempConfig::new("live-preview-none");
    let server = server();
    server.status.store(404, Ordering::SeqCst);
    let (mut h, _call) = open(&server.api, JONAS, true);
    go(&mut h, &format!("/s/{HOME}"));
    assert!(card_of_jonas(&h));
    hover_person(&mut h);
    h.run_steps(30);
    assert_eq!(pixels(&mut h, BLUE), 0);
    assert_eq!(server.asked(), 1);
}

/// The switch lies with the Live's settings, off until someone asks for it;
/// the call follows it, and the own tile says so.
#[test]
fn who_goes_live_chooses_whether_members_see_a_picture() {
    let _config = TempConfig::new("live-preview-switch");
    let server = server();
    let (mut h, call) = open(&server.api, LENA, true);
    call.set_state(in_lounge(true));
    let lounge = format!("/s/{HOME}/c/{LOUNGE}");
    assert!(!call.settings().live_preview, "off at first");
    go(&mut h, "/settings/media#live-preview");
    click_last(&mut h, Role::Switch, SWITCH);
    wait_for(&mut h, "the call to follow", |_| {
        call.settings().live_preview
    });
    go(&mut h, &lounge);
    wait_for(&mut h, "the note on the own tile", |h| {
        h.query_by_label(VISIBLE).is_some()
    });
    go(&mut h, "/settings/media#live-preview");
    click_last(&mut h, Role::Switch, SWITCH);
    wait_for(&mut h, "the call to follow", |_| {
        !call.settings().live_preview
    });
    go(&mut h, &lounge);
    wait_for(&mut h, "no note", |h| h.query_by_label(VISIBLE).is_none());
    assert_eq!(server.asked(), 0, "the own Live has its local picture");
}

/// The person's card shows the picture of their Live.
#[test]
fn the_card_of_who_is_live_shows_the_picture() {
    let _config = TempConfig::new("live-preview-person-card");
    let server = server();
    let (mut h, _call) = open(&server.api, JONAS, true);
    let ctx = h.ctx.clone();
    crate::screens::shell::overlays::open_member(&ctx, id(HOME), id(JONAS));
    let width = |h: &Harness<'_, Launcher>| {
        // The line under the header has it small.
        let textures = h.ctx.tex_manager();
        let textures = textures.read();
        let shapes = h.output().shapes.iter();
        shapes
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) => {
                    let of = textures.meta(r.brush.as_ref()?.fill_texture_id)?;
                    (of.name == "live-preview").then_some(r.rect.width())
                }
                _ => None,
            })
            .fold(0.0, f32::max)
    };
    wait_for(&mut h, "the picture", |h| width(h) > 200.0);
}

/// The header of another voice channel names the Live with its picture.
#[test]
fn another_rooms_header_shows_the_picture() {
    let _config = TempConfig::new("live-preview-header");
    const SOFA: &str = "00000000-0000-4000-8000-0000000000c9";
    let api = home_with(
        true,
        Arc::new(AtomicBool::new(true)),
        |method, path| match (method, path) {
            ("GET", p) if p == picture_path() => Some(
                Reply::file(jpeg(BLUE))
                    .header("content-type", "image/jpeg")
                    .header("cache-control", "no-store"),
            ),
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut reply = crate::app::testkit::workspace(method, path)?;
                let channels = reply.body["channels"].as_array_mut()?;
                let mut sofa = channels.iter().find(|c| c["id"] == LOUNGE)?.clone();
                sofa["id"] = json!(SOFA);
                sofa["name"] = json!("Sofa");
                channels.push(sofa);
                Some(reply)
            }
            _ => None,
        },
    );
    let (mut h, _call) = open(&api, JONAS, true);
    go(&mut h, &format!("/s/{HOME}/c/{SOFA}"));
    wait_for(&mut h, "the picture", |h| {
        crate::images::tests::pictured(h, "live-preview")
            .is_some_and(|at| at.size() == egui::vec2(36.0, 20.0))
    });
}
