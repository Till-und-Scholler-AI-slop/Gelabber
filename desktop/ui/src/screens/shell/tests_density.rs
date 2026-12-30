//! "Dichte" (GEL-236), measured on the three lists it applies to. The web's
//! interface/density.browser.test.tsx expects the same numbers.

use egui::Rect;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use gelabber_i18n::members;
use serde_json::json;

use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_until_idle, workspace};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs::{self, Density};
use crate::setup::Launcher;

type H = egui_kittest::Harness<'static, Launcher>;

const WOHNZIMMER: &str = "00000000-0000-4000-8000-0000000000c2";
const ADA: &str = "00000000-0000-4000-8000-0000000000a1";

/// The workspace with a second server, and Ada, Ben and Cem beside Lena.
fn server(method: &str, path: &str) -> Option<Reply> {
    let mut reply = workspace(method, path)?;
    if path == "/servers" {
        let servers = reply.body.as_array_mut().expect("servers");
        let mut second = servers[0].clone();
        second["id"] = json!("00000000-0000-4000-8000-0000000000a9");
        second["name"] = json!("Spieleabend");
        servers.push(second);
    } else if path == format!("/servers/{HOME}") {
        let members = reply.body["members"].as_array_mut().expect("members");
        for (id, name) in [ADA, &ADA.replace("a1", "a2"), &ADA.replace("a1", "a3")]
            .into_iter()
            .zip(["Ada", "Ben", "Cem"])
        {
            let mut member = members[0].clone();
            member["user_id"] = json!(id);
            member["name"] = json!(name);
            member["username"] = json!(name.to_lowercase());
            member["role"] = json!("member");
            members.push(member);
        }
    }
    Some(reply)
}

fn row(h: &H, role: Role, label: &str) -> Rect {
    h.get_by_role_and_label(role, label).rect()
}

/// The height of `a`, and what is free between it and `b` below it.
fn spacing(a: Rect, b: Rect) -> (f32, f32) {
    (a.height(), b.top() - a.bottom())
}

/// The tile of the rail's server `name`.
fn tile(h: &H, name: &str) -> Rect {
    h.query_all_by_role_and_label(Role::Link, name)
        .map(|node| node.rect())
        .find(|rect| rect.left() < crate::screens::layout::RAIL_WIDTH)
        .expect("tile")
}

/// Tiles, channels, a category, someone in a voice channel, members.
type Measured = ((f32, f32), (f32, f32), f32, f32, (f32, f32));

fn measured(h: &H) -> Measured {
    let member = |name| row(h, Role::Button, &members::row_profile_label(name));
    (
        spacing(tile(h, "Wohnzimmer"), tile(h, "Spieleabend")),
        spacing(row(h, Role::Link, "spiele"), row(h, Role::Link, "musik")),
        row(h, Role::Button, "Plaudern").height(),
        row(h, Role::Button, "Ada").height(),
        spacing(member("Ben"), member("Cem")),
    )
}

/// Someone just came into a room, so the rows under them are on their way:
/// the choice moves them at once all the same.
#[test]
fn the_density_does_not_wait_for_rows_on_their_way() {
    let _config = TempConfig::new("density-arrival");
    let api = FakeApi::with_gateway(true, |method, path, _| server(method, path));
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    crate::app::testkit::wait_for(&mut h, "the server's topic", |_| {
        api.gateway.subscribed(HOME, None)
    });
    wait_until_idle(&mut h);
    api.gateway.push(json!({"op": "sig", "t": "r", "s": HOME,
        "snap": [{"u": ADA, "c": WOHNZIMMER, "v": false}]}));
    crate::app::testkit::wait_for(&mut h, "Ada in the voice channel", |h| {
        h.query_by_role_and_label(Role::Button, "Ada").is_some()
    });
    prefs::update(&h.ctx, |p| p.density = Density::Compact);
    h.run_steps(3);
    assert_eq!(
        measured(&h),
        ((44.0, 12.0), (30.0, 0.0), 30.0, 24.0, (38.0, 0.0))
    );
}

/// The choice moves the rows of all three lists at once, also while they
/// show. Comfortable is the spacing from before there was a choice.
#[test]
fn the_density_moves_the_rows_of_the_three_lists() {
    let _config = TempConfig::new("density");
    let api = FakeApi::with_gateway(true, |method, path, _| server(method, path));
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    crate::app::testkit::wait_for(&mut h, "the server's topic", |_| {
        api.gateway.subscribed(HOME, None)
    });
    api.gateway.push(json!({"op": "sig", "t": "r", "s": HOME,
        "snap": [{"u": ADA, "c": WOHNZIMMER, "v": false}]}));
    crate::app::testkit::wait_for(&mut h, "Ada in the voice channel", |h| {
        h.query_by_role_and_label(Role::Button, "Ada").is_some()
    });
    wait_until_idle(&mut h);

    let comfortable = ((44.0, 16.0), (34.0, 2.0), 34.0, 28.0, (42.0, 2.0));
    let compact = ((44.0, 12.0), (30.0, 0.0), 30.0, 24.0, (38.0, 0.0));
    let spacious = ((44.0, 20.0), (38.0, 4.0), 38.0, 32.0, (46.0, 4.0));
    assert_eq!(measured(&h), comfortable);
    for (density, expected) in [
        (Density::Compact, compact),
        (Density::Spacious, spacious),
        (Density::Comfortable, comfortable),
    ] {
        prefs::update(&h.ctx, |p| p.density = density);
        h.run_steps(3);
        assert_eq!(measured(&h), expected, "{density:?}");
    }
}
