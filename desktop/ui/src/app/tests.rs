use super::*;
use uuid::Uuid;

/// The app on a server that does not answer.
fn app_on(ctx: &egui::Context) -> GelabberApp {
    let client = Client::new("http://127.0.0.1:9").expect("client");
    GelabberApp::with_context(ctx, client, None)
}

fn seen(ctx: &egui::Context) -> Option<String> {
    screens::settings::prefs::get(ctx).whats_new_seen
}

/// GEL-286: after an update the notice waits while a call holds the app
/// (the version stays unseen), then comes once, in the interface's
/// language, with the newest version that has notes.
#[test]
fn the_notice_after_an_update_waits_out_a_call_and_comes_once() {
    let config = crate::platform::paths::testing::TempConfig::new("whats-new-update");
    std::fs::write(
        config.dir.join("settings.json"),
        r#"{"whatsNewSeen": "0.0.1"}"#,
    )
    .unwrap();
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let ctx = egui::Context::default();
    let mut app = app_on(&ctx);
    app.show_whats_new(&ctx, false);
    assert_eq!(app.toasts.texts(), Vec::<&str>::new());
    assert_eq!(seen(&ctx).as_deref(), Some("0.0.1"));

    app.show_whats_new(&ctx, true);
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let newest = crate::whats_new::entries()
        .iter()
        .map(|e| &e.version)
        .filter(|v| **v <= current)
        .max()
        .expect("notes up to this version");
    assert_eq!(app.toasts.texts(), [format!("Neu in Gelabber {newest}")]);
    assert_eq!(seen(&ctx).as_deref(), Some(env!("CARGO_PKG_VERSION")));
    app.show_whats_new(&ctx, true);
    assert_eq!(app.toasts.texts().len(), 1);

    // The next start of this version: seen.
    let mut next = app_on(&ctx);
    next.show_whats_new(&ctx, true);
    assert_eq!(next.toasts.texts(), Vec::<&str>::new());
}

/// GEL-286: a device that never kept a version (a fresh install) shows
/// nothing and keeps this one, so the next update has a baseline.
#[test]
fn a_fresh_install_shows_no_notice_and_keeps_its_version() {
    let _config = crate::platform::paths::testing::TempConfig::new("whats-new-fresh");
    let ctx = egui::Context::default();
    let mut app = app_on(&ctx);
    app.show_whats_new(&ctx, true);
    assert_eq!(app.toasts.texts(), Vec::<&str>::new());
    assert_eq!(seen(&ctx).as_deref(), Some(env!("CARGO_PKG_VERSION")));
}

#[test]
fn locations() {
    let l = Location::parse("/login?redirect=%2Finvite%2Fabc&reason=expired#token=x");
    assert_eq!(l.route, Route::Login);
    assert_eq!(l.redirect().as_deref(), Some("/invite/abc"));
    assert_eq!(l.query("reason"), Some("expired"));
    assert_eq!(l.fragment, "token=x");
    // Malformed escapes stay as typed, also next to multi-byte text.
    assert_eq!(
        Location::parse("/x?q=%aé%zz%e2%82%ac").query("q"),
        Some("%aé%zz€")
    );
    assert!(is_invite_redirect(Some("/invite/abc")));
    assert!(!is_invite_redirect(Some("/invite/")));
    assert_eq!(safe_redirect("//evil"), None);
    assert_eq!(
        with_query("/login", &[("redirect", "/s/1?x=1")]),
        "/login?redirect=/s/1%3Fx%3D1"
    );
    assert_eq!(
        Location::parse(&with_query("/login", &[("redirect", "/s/1?x=1")]))
            .redirect()
            .as_deref(),
        Some("/s/1?x=1")
    );
}

#[test]
fn navigation() {
    let mut nav = Nav::new("/login");
    nav.navigate("/register");
    assert_eq!(nav.route(), &Route::Register);
    assert!(nav.back());
    assert_eq!(nav.route(), &Route::Login);
    assert!(!nav.back());
    // Forward returns until a new navigation drops the way forward.
    assert!(nav.forward());
    assert_eq!(nav.route(), &Route::Register);
    assert!(!nav.forward());
    assert!(nav.back());
    nav.navigate("/forgot-password");
    assert!(!nav.forward());
}

/// GEL-134: unsaved forms hold every way off their page until the user
/// agrees; a move within the page and the app's own moves they do not.
#[test]
fn unsaved_forms_hold_the_way_off_their_page() {
    let settings = format!("/s/{PLACE}/settings");
    let mut nav = Nav::new("/d");
    nav.navigate(&settings);
    let at = |nav: &Nav| nav.location().path.clone();
    let keep = |nav: &mut Nav| {
        nav.set_unsaved(true);
        nav.settle_unsaved();
    };
    keep(&mut nav);
    nav.navigate(&format!("{settings}#server-settings-rollen"));
    assert!(!nav.leaving());
    nav.navigate("/discover");
    assert!(nav.leaving());
    assert_eq!(at(&nav), settings);
    nav.stay();
    assert!(!nav.leaving());
    // Back over the section's own entry stays on the page.
    assert!(nav.back());
    assert_eq!((nav.leaving(), at(&nav)), (false, settings.clone()));
    assert!(nav.back());
    assert_eq!((nav.leaving(), at(&nav)), (true, settings.clone()));
    nav.leave();
    assert_eq!(at(&nav), "/d");
    assert!(!nav.unsaved());

    // A role's preview starts only once the user agrees, too.
    nav.navigate(&settings);
    keep(&mut nav);
    let server = Uuid::parse_str(PLACE).expect("id");
    assert!(nav.holds_preview(server, None));
    assert_eq!(nav.leave(), Then::Preview { server, role: None });
    assert!(!nav.holds_preview(server, None));

    // The server was deleted, or the user signed out.
    nav.navigate(&settings);
    keep(&mut nav);
    nav.replace("/");
    assert_eq!((at(&nav).as_str(), nav.unsaved()), ("/", false));
    nav.navigate(&settings);
    keep(&mut nav);
    nav.navigate("/login");
    assert_eq!(nav.route(), &Route::Login);

    // The page went without a word: nothing is held any more.
    nav.navigate(&settings);
    keep(&mut nav);
    nav.settle_unsaved();
    nav.navigate("/d");
    assert_eq!(at(&nav), "/d");
}

const PLACE: &str = "00000000-0000-0000-0000-0000000000a1";
const ROOM: &str = "00000000-0000-0000-0000-0000000000b1";

/// A message link opens its conversation and asks for the message
/// once; the address and the way back keep the conversation alone.
#[test]
fn a_message_link_asks_for_its_message_once() {
    let message = "00000000-0000-0000-0000-0000000000e1";
    let channel = format!("/s/{PLACE}/c/{ROOM}");
    let mut nav = Nav::new("/d");
    nav.navigate(&format!("{channel}?m={message}"));
    assert_eq!(nav.location().href(), channel);
    let room = Uuid::parse_str(ROOM).expect("id");
    let id = Uuid::parse_str(message).expect("id");
    assert_eq!(nav.take_jump(), Some((room, id)));
    assert_eq!(nav.take_jump(), None);
    // Again from the same conversation: no second entry to go back to.
    nav.navigate(&format!("{channel}?m={message}"));
    assert_eq!(nav.take_jump(), Some((room, id)));
    assert!(nav.back());
    assert_eq!(nav.location().href(), "/d");
    // On arrival and in place too; elsewhere `m` is no message.
    let mut nav = Nav::new(&format!("/d/{ROOM}?m={message}"));
    assert_eq!(nav.take_jump(), Some((room, id)));
    nav.replace(&format!("/s/{PLACE}?m={message}"));
    assert_eq!(nav.take_jump(), None);
    assert_eq!(nav.location().query("m"), Some(message));
}

#[test]
fn settings_return_to_the_place_they_were_opened_from() {
    let channel = format!("/s/{PLACE}/c/{ROOM}");
    let mut nav = Nav::new(&channel);
    nav.navigate("/settings/media");
    nav.navigate("/settings/security");
    nav.replace("/settings/appearance");
    assert_eq!(nav.settings_origin(), Some(channel));
    let dm = format!("/d/{ROOM}");
    nav.navigate(&dm);
    nav.navigate(&format!("/s/{PLACE}/settings"));
    assert_eq!(nav.settings_origin(), Some(dm));
    // The search is part of the place.
    let mut nav = Nav::new("/discover?q=rust");
    nav.navigate("/settings");
    assert_eq!(nav.settings_origin().as_deref(), Some("/discover?q=rust"));
}

#[test]
fn a_settings_page_opened_first_has_no_origin() {
    assert_eq!(Nav::new("/settings/media").settings_origin(), None);
}

/// After a sign-in, the place before it may be another account's.
#[test]
fn the_login_page_is_no_origin() {
    let mut nav = Nav::new(&format!("/s/{PLACE}/c/{ROOM}"));
    nav.navigate("/login");
    nav.navigate("/settings/security");
    assert_eq!(nav.settings_origin(), None);
}

/// A session that ends on a settings page puts the sign-in page in its
/// place (`guard`), and signing in puts the settings page back.
#[test]
fn a_sign_in_in_place_of_settings_leaves_no_origin() {
    let channel = format!("/s/{PLACE}/c/{ROOM}");
    let mut nav = Nav::new(&channel);
    nav.navigate("/settings/security");
    nav.replace("/login?redirect=/settings/security");
    nav.replace("/settings/security");
    assert_eq!(nav.settings_origin(), None);
    // What was opened since counts again.
    let dm = format!("/d/{ROOM}");
    nav.navigate(&dm);
    nav.navigate("/settings/media");
    assert_eq!(nav.settings_origin(), Some(dm));
    // So does the old place once the way back led there.
    assert!(nav.back() && nav.back() && nav.back());
    nav.navigate("/settings/media");
    assert_eq!(nav.settings_origin(), Some(channel));
}

/// A toast in a call sits above the call bar, which keeps taking
/// clicks while it shows (GEL-480, as the web's toasts keep off the
/// call dock, #375).
#[test]
fn a_toast_leaves_the_call_bar_free() {
    use egui_kittest::kittest::{NodeT, Queryable};
    use testkit::{FakeApi, HOME, click, launcher, wait_for, workspace};
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = crate::platform::paths::testing::TempConfig::new("app-toast-call-bar");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, "/");
    wait_for(&mut harness, "the shell", |h| {
        h.query_all_by_label("Wohnzimmer").next().is_some()
    });
    let app = harness.state_mut().app().expect("app");
    app.navigate(&format!("/s/{HOME}/settings"));
    app.call().set_state(gelabber_call::CallState {
        status: gelabber_call::CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(uuid::Uuid::from_u128(0xb1)),
        ..gelabber_call::CallState::default()
    });
    app.client().fail_op(
        "server_update:1",
        gelabber_client::ApiError::api(403, "forbidden", "x", serde_json::Value::Null),
    );
    let toast = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        h.query_all_by_role(egui::accesskit::Role::Label)
            // egui gives a label's text as its value.
            .find(|n| {
                n.accesskit_node()
                    .value()
                    .is_some_and(|v| v.starts_with("Server nicht gespeichert."))
            })
            .map(|n| n.rect())
    };
    wait_for(&mut harness, "the toast and the call bar", |h| {
        toast(h).is_some() && h.query_by_label("Verlassen").is_some()
    });
    // The click helper fails unless egui's hit test finds "Verlassen"
    // under the pointer; it found nothing while the toast lay over it.
    click(&mut harness, "Verlassen");
    let button = harness.get_by_label("Verlassen").rect();
    let shown = toast(&harness).expect("the toast");
    assert!(shown.bottom() < button.top(), "{shown:?} over {button:?}");
}

/// The shell keeps a Live in view off the call's page (GEL-147): on a
/// text channel's page the floating view shows it, "Zurück zu
/// Wohnzimmer" opens the call's page, and there the stage has the pictures and the
/// view is gone.
#[test]
fn the_shell_keeps_a_live_in_view_off_the_calls_page() {
    use egui_kittest::kittest::{By, Queryable};
    use gelabber_call::{CallState, CallStatus, Participant, VideoKey};
    use testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, click, launcher, wait_for, wait_for_path, wait_until,
        workspace,
    };
    // "Schwebendes Live von …".
    let view = || By::new().label_contains("Schwebendes Live von");
    // The voice channel Wohnzimmer of the fixture.
    const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = crate::platform::paths::testing::TempConfig::new("app-floating-live");
    let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, "/");
    wait_for(
        &mut harness,
        "the shell and its server's voice topic",
        |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
                && api.gateway.subscribed(HOME, None)
        },
    );
    // Lena is in Wohnzimmer and watches another member's Live there.
    let lena: uuid::Uuid = LENA.parse().unwrap();
    let other = uuid::Uuid::from_u128(0x38);
    api.gateway.push(
        serde_json::json!({"op": "sig", "t": "r", "s": HOME, "snap": [
            {"u": LENA, "c": SOFA},
            {"u": other, "c": SOFA, "s": true},
        ]}),
    );
    wait_until(&mut harness, "the other member's seat", |h| {
        let app = h.state_mut().app().expect("app");
        app.client().with_state(|s| {
            s.voice_occupants(HOME.parse().unwrap(), SOFA.parse().unwrap())
                .len()
                == 2
        })
    });
    let app = harness.state_mut().app().expect("app");
    app.navigate(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    app.call().set_state(CallState {
        status: CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(SOFA.parse().unwrap()),
        participants: vec![
            Participant {
                user: lena,
                me: true,
                ..Participant::default()
            },
            Participant {
                user: other,
                live: Some(VideoKey::live(other)),
                watching: true,
                ..Participant::default()
            },
        ],
        ..CallState::default()
    });
    wait_for(&mut harness, "the view on a text channel's page", |h| {
        h.query(view()).is_some()
    });
    let view = harness.get(view()).rect();
    let live = harness
        .query_all(By::new().predicate(|n| n.label().is_some_and(|l| l.starts_with("Live von "))))
        .map(|n| n.rect())
        .find(|r| view.contains_rect(*r));
    assert!(live.is_some(), "the watched Live in {view:?}");

    click(&mut harness, "Zurück zu Wohnzimmer");
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{SOFA}"));
    // The menu over the stage shows that the call's page drew its
    // pictures; the view is gone there.
    wait_for(&mut harness, "the stage on the call's page", |h| {
        h.query_by_label("Ansicht").is_some()
            && h.query(By::new().label_contains("Schwebendes Live von"))
                .is_none()
    });
}

/// GEL-1086: on the call's page and in the floating view, a picture like the
/// one before it is on screen after one pass, and that pass asks for no
/// other. A first picture and one of another size still get the second
/// pass, in which a layout settles.
#[test]
fn a_picture_like_the_last_one_takes_one_pass() {
    use crate::screens::voice::video::tests::solid;
    use gelabber_call::{CallState, CallStatus, Participant, VideoKey};
    use testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, launcher_with_video, wait_for_path, wait_until, workspace,
    };
    const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
    let _config = crate::platform::paths::testing::TempConfig::new("app-one-pass");
    let (lena, other): (uuid::Uuid, _) = (LENA.parse().unwrap(), uuid::Uuid::from_u128(0x38));
    let key = VideoKey::live(other);
    for page in [SOFA, ALLGEMEIN] {
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        api.gateway.push(
            serde_json::json!({"op": "sig", "t": "r", "s": HOME, "snap": [
                {"u": LENA, "c": SOFA},
                {"u": other, "c": SOFA, "s": true},
            ]}),
        );
        let path = format!("/s/{HOME}/c/{page}");
        let mut harness = launcher_with_video(&api, &path);
        wait_for_path(&mut harness, &path);
        wait_until(&mut harness, "the other member's seat", |h| {
            let app = h.state_mut().app().expect("app");
            app.client().with_state(|s| {
                s.voice_occupants(HOME.parse().unwrap(), SOFA.parse().unwrap())
                    .len()
                    == 2
            })
        });
        let call = harness.state_mut().app().expect("app").call().clone();
        call.set_state(CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(SOFA.parse().unwrap()),
            participants: vec![
                Participant {
                    user: lena,
                    me: true,
                    ..Participant::default()
                },
                Participant {
                    user: other,
                    live: Some(key),
                    watching: true,
                    ..Participant::default()
                },
            ],
            ..CallState::default()
        });
        wait_until(&mut harness, "a tile that asks for the Live", |_| {
            call.video_request(key).is_some()
        });
        let mut serial = 0;
        // The passes a picture takes until none is asked for at once; it
        // is on screen after the first.
        let mut passes = |width: u32, height: u32| {
            let again = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
                h.output().viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero()
            };
            harness.step();
            while again(&harness) {
                harness.step();
            }
            serial += 1;
            // Blue, then red, then blue.
            let (u, v) = if serial % 2 == 0 {
                (90, 240)
            } else {
                (240, 110)
            };
            call.deliver_frame(key, solid(width, height, 81, u, v, serial));
            harness.step();
            let image = harness.render().expect("render");
            let new = image
                .pixels()
                .filter(|p| match serial % 2 {
                    0 => p[0] > 200 && p[2] < 60,
                    _ => p[2] > 200 && p[0] < 90,
                })
                .count();
            assert!(new > 5_000, "picture {serial} on {page}: {new} pixels");
            let mut count = 1;
            while again(&harness) {
                harness.step();
                count += 1;
            }
            count
        };
        assert!(passes(64, 36) >= 2, "the first picture on {page}");
        // Something else may ask for a pass just then, so not each of them.
        let same = (0..20).map(|_| passes(64, 36)).min();
        assert_eq!(same, Some(1), "pictures of one size on {page}");
        assert!(passes(36, 64) >= 2, "another size on {page}");
    }
}

/// GEL-513: in a narrow window a channel's page says who is live in a
/// strip under its header, and tells the toasts where it ends, so a
/// new message's toast starts under it, as a phone's pop-up does.
#[test]
fn a_narrow_channel_page_keeps_the_toasts_under_its_live_strip() {
    use egui_kittest::kittest::Queryable;
    use testkit::{ALLGEMEIN, FakeApi, HOME, launcher, wait_for, workspace};
    const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = crate::platform::paths::testing::TempConfig::new("app-narrow-live-strip");
    let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, "/");
    harness.set_size(egui::vec2(480.0, 700.0));
    wait_for(
        &mut harness,
        "the shell and its server's voice topic",
        |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
                && api.gateway.subscribed(HOME, None)
        },
    );
    let app = harness.state_mut().app().expect("app");
    app.navigate(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    // Another member is live in Wohnzimmer.
    api.gateway.push(
        serde_json::json!({"op": "sig", "t": "r", "s": HOME, "snap": [
            {"u": uuid::Uuid::from_u128(0x38), "c": SOFA, "s": true},
        ]}),
    );
    wait_for(&mut harness, "the strip under the header", |h| {
        h.query_by_label("Zuschauen").is_some()
    });
    harness.run_steps(2);
    let watch = harness.get_by_label("Zuschauen").rect();
    let top = crate::notices::top(&harness.ctx);
    assert!(
        top >= watch.bottom() && top < watch.bottom() + 24.0,
        "the notices start at {top}, the strip's button is at {watch:?}"
    );
}

/// A call goes on outside the workspace, and its bar with it, as the
/// web mounts its dock for every signed-in user (GEL-487): on the
/// not-found page a toast keeps above it, and "Verlassen" takes the
/// click.
#[test]
fn the_call_bar_shows_on_the_not_found_page() {
    use egui_kittest::kittest::{NodeT, Queryable};
    use testkit::{FakeApi, HOME, click, launcher, wait_for, workspace};
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = crate::platform::paths::testing::TempConfig::new("app-call-bar-outside");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, "/");
    wait_for(&mut harness, "the shell", |h| {
        h.query_all_by_label("Wohnzimmer").next().is_some()
    });
    let in_call = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
        let app = h.state_mut().app().expect("app");
        app.call().set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(uuid::Uuid::from_u128(0xb1)),
            ..gelabber_call::CallState::default()
        });
    };

    in_call(&mut harness);
    harness
        .state_mut()
        .app()
        .expect("app")
        .navigate("/gibt-es-nicht");
    wait_for(&mut harness, "the not-found page", |h| {
        h.query_by_label("Zur Startseite").is_some()
    });
    wait_for(&mut harness, "the call bar on the not-found page", |h| {
        h.query_by_label("Verlassen").is_some()
    });
    let app = harness.state_mut().app().expect("app");
    app.toasts.error("Etwas ging schief.");
    let toast = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        h.query_all_by_role(egui::accesskit::Role::Label)
            .find(|n| {
                n.accesskit_node()
                    .value()
                    .is_some_and(|v| v.starts_with("Etwas ging schief."))
            })
            .map(|n| n.rect())
    };
    wait_for(&mut harness, "the toast", |h| toast(h).is_some());
    let toast = toast(&harness).expect("the toast");
    let leave = harness.get_by_label("Verlassen").rect();
    assert!(toast.bottom() < leave.top(), "{toast:?} over {leave:?}");
    click(&mut harness, "Verlassen");
}

/// Signed out, no call bar: a call lost before the sign-out offers no
/// rejoin on the sign-in page, as the web mounts its dock only for a
/// signed-in user (GEL-487).
#[test]
fn a_lost_call_shows_no_bar_when_signed_out() {
    use egui_kittest::kittest::Queryable;
    use testkit::{FakeApi, HOME, launcher, wait_for, workspace};
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = crate::platform::paths::testing::TempConfig::new("app-lost-call-signed-out");
    let api = FakeApi::start(false, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, "/login");
    harness
        .state_mut()
        .app()
        .expect("app")
        .call()
        .set_state(gelabber_call::CallState {
            lost_call: Some(gelabber_call::LostCall {
                server: HOME.parse().unwrap(),
                channel: uuid::Uuid::from_u128(0xb1),
                cause: gelabber_call::logic::LostCause::ConnectionLost,
            }),
            ..gelabber_call::CallState::default()
        });
    wait_for(&mut harness, "the sign-in page", |h| {
        h.query_by_label("E-Mail-Adresse").is_some()
    });
    // The bar would draw in the page's own frame.
    harness.run_steps(3);
    assert!(
        harness.query_by_label("Erneut versuchen").is_none(),
        "the lost call's bar shows on the sign-in page"
    );
}

/// Maustaste 4 bound to push-to-talk talks in a call and does not also
/// go back; outside the call it goes back as before.
#[test]
fn the_push_to_talk_side_button_does_not_go_back_in_a_call() {
    use crate::screens::settings::prefs;
    use egui_kittest::kittest::Queryable;
    use testkit::{FakeApi, HOME, launcher, wait_for, workspace};
    let _config = crate::platform::paths::testing::TempConfig::new("app-ptt-mouse");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, "/");
    wait_for(&mut harness, "the shell", |h| {
        h.query_all_by_label("Wohnzimmer").next().is_some()
    });
    let page = format!("/s/{HOME}/settings");
    let app = harness.state_mut().app().expect("app");
    app.navigate(&page);
    let call = app.call().clone();
    prefs::update(&harness.ctx, |p| {
        p.voice_input = "ptt".into();
        p.set_ptt_key("Mouse4", "Maustaste 4");
    });
    call.set_state(gelabber_call::CallState {
        status: gelabber_call::CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(uuid::Uuid::from_u128(0xb1)),
        ..gelabber_call::CallState::default()
    });
    let press = |harness: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: egui::pos2(640.0, 400.0),
                button: egui::PointerButton::Extra1,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(2);
        }
    };
    let path = |harness: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
        let app = harness.state_mut().app().expect("app");
        app.nav().location().path.clone()
    };
    press(&mut harness);
    assert_eq!(path(&mut harness), page, "talking, not going back");
    call.set_state(gelabber_call::CallState::default());
    press(&mut harness);
    assert_ne!(path(&mut harness), page, "without a call it goes back");
}

/// A session the server ends leads to the login page with "Sitzung
/// abgelaufen" (RequireUser.tsx); signing out there does not.
#[test]
fn a_session_the_server_ends_says_so_on_the_login_page() {
    use egui_kittest::kittest::Queryable;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use testkit::{FakeApi, HOME, Reply, launcher, wait_for_label, wait_until, workspace};
    let _config = crate::platform::paths::testing::TempConfig::new("app-expired");
    let ended = Arc::new(AtomicBool::new(false));
    let gone = ended.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if gone.load(Ordering::SeqCst) {
            return Some(Reply::error(401, "unauthenticated"));
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    // The shell shows on the app's own session check; the session ends
    // once the client is signed in, as only then does a 401 end it.
    wait_until(&mut harness, "the shell, the client signed in", |h| {
        h.query_all_by_label("Wohnzimmer").next().is_some()
            && h.state_mut().app().is_some_and(|app| {
                app.client
                    .with_state(|s| matches!(s.session, gelabber_client::Session::Authenticated(_)))
            })
    });
    ended.store(true, Ordering::SeqCst);
    let app = harness.state_mut().app().expect("app");
    // Any request now answers 401.
    app.client.load_gif_status();
    wait_for_label(
        &mut harness,
        "Sitzung abgelaufen. Melde dich noch einmal an.",
    );
    let app = harness.state_mut().app().expect("app");
    assert_eq!(app.nav().route(), &Route::Login);
    // The banner goes with the next page, as the query does.
    app.navigate("/register");
    harness.run_steps(2);
    let app = harness.state_mut().app().expect("app");
    app.navigate("/login");
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Sitzung abgelaufen. Melde dich noch einmal an.")
            .is_none()
    );
}

/// A session that ends before the app draws a frame with the client
/// signed in still leads to the login page with "Sitzung abgelaufen",
/// and signing in there again keeps the workspace (GEL-553).
#[test]
fn a_session_that_ends_between_two_frames_says_so_on_the_login_page() {
    use egui_kittest::kittest::Queryable;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use testkit::{
        FakeApi, HOME, Reply, eventually, launcher, lena, wait_for, wait_for_label, wait_until,
        workspace,
    };
    let _config = crate::platform::paths::testing::TempConfig::new("app-ended-unseen");
    let checks = Arc::new(AtomicUsize::new(0));
    // The client's session check waits while `held`; while `gone`
    // every other request answers 401.
    let held = Arc::new(AtomicBool::new(true));
    let gone = Arc::new(AtomicBool::new(false));
    let (counted, holding, ending) = (checks.clone(), held.clone(), gone.clone());
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", "/auth/session") => {
            // The app's own check comes first; the client's after it.
            if counted.fetch_add(1, Ordering::SeqCst) > 0 {
                while holding.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            None
        }
        ("POST", "/auth/login") => Some(Reply::json(
            serde_json::json!({"user": lena(), "csrf_token": "csrf", "operator": false}),
        )),
        _ if ending.load(Ordering::SeqCst) => Some(Reply::error(401, "unauthenticated")),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_until(&mut harness, "the client's session check", |_| {
        checks.load(Ordering::SeqCst) > 1
    });
    // No frame runs from here until the session has ended: the client
    // signs in and loses the session between two of the app's frames.
    let client = harness.state_mut().app().expect("app").client().clone();
    gone.store(true, Ordering::SeqCst);
    held.store(false, Ordering::SeqCst);
    eventually("the client to lose the session", || {
        api.answering() == 0
            && !client.busy()
            && client.with_state(|s| s.session_ended == Some(gelabber_client::SessionEnd::Expired))
    });
    wait_for_label(
        &mut harness,
        "Sitzung abgelaufen. Melde dich noch einmal an.",
    );
    let app = harness.state_mut().app().expect("app");
    assert_eq!(app.nav().route(), &Route::Login);

    // Signing in again: the end of the last session is no new one.
    gone.store(false, Ordering::SeqCst);
    crate::screens::auth::tests::type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    crate::screens::auth::tests::type_into(&mut harness, "Passwort", "parity-pass-123");
    testkit::click_role(&mut harness, egui::accesskit::Role::Button, "Anmelden");
    wait_for(&mut harness, "the shell", |h| {
        h.query_all_by_label("Wohnzimmer").next().is_some()
    });
    testkit::wait_until_idle(&mut harness);
    let app = harness.state_mut().app().expect("app");
    assert_ne!(app.nav().route(), &Route::Login);
}

/// The app's session check finds the user and the client's check just
/// after it finds none: the app follows the client to the login page
/// (GEL-553).
#[test]
fn a_session_the_clients_check_does_not_find_leads_to_the_login_page() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use testkit::{FakeApi, HOME, Reply, wait_for_path};
    let _config = crate::platform::paths::testing::TempConfig::new("app-ended-unfound");
    let checks = Arc::new(AtomicUsize::new(0));
    let counted = checks.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if (method, path) == ("GET", "/auth/session") && counted.fetch_add(1, Ordering::SeqCst) > 0
        {
            return Some(Reply::json(
                serde_json::json!({"user": null, "csrf_token": "csrf", "operator": false}),
            ));
        }
        testkit::workspace(method, path)
    });
    let mut harness = testkit::launcher(&api, &format!("/s/{HOME}"));
    wait_for_path(&mut harness, "/login");
}

/// The app on a stand-in API whose session answer names `version`
/// (signed out), at the login page.
fn on_server_of_version(
    version: Option<&'static str>,
    config: &str,
) -> (
    crate::platform::paths::testing::TempConfig,
    testkit::FakeApi,
    egui_kittest::Harness<'static, crate::setup::Launcher>,
) {
    use testkit::{FakeApi, Reply, launcher};
    let config = crate::platform::paths::testing::TempConfig::new(config);
    let api = FakeApi::start(false, move |method, path, _| {
        let mut session =
            serde_json::json!({"user": null, "csrf_token": "csrf", "operator": false});
        if let Some(version) = version {
            session["server_version"] = version.into();
        }
        (method == "GET" && path == "/auth/session").then(|| Reply::json(session))
    });
    let harness = launcher(&api, "/login");
    (config, api, harness)
}

/// A server more than one minor version ahead: the app says it is too
/// old and leads to the download (GEL-283).
#[test]
fn an_app_too_old_for_its_server_says_so() {
    use egui_kittest::kittest::Queryable;
    let (_config, _api, mut harness) = on_server_of_version(Some("99.0.0"), "app-version-old");
    testkit::wait_for_label(&mut harness, "Update herunterladen");
    assert!(
        harness
            .query_by_label_contains("Gelabber ist zu alt")
            .is_some()
    );
    let recording = crate::platform::open_testing::Recording::start();
    harness.get_by_label("Update herunterladen").click();
    harness.run_steps(2);
    assert_eq!(
        recording.opened(),
        vec![crate::platform::update::latest_release_page()]
    );
    // "Später" puts it away.
    harness.get_by_label("Später").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Update herunterladen").is_none());
}

/// A server more than one minor version behind: the server has to
/// update, so there is nothing to download.
#[test]
fn a_server_too_old_for_its_app_says_so() {
    use egui_kittest::kittest::Queryable;
    let (_config, _api, mut harness) =
        on_server_of_version(Some("0.1.0"), "app-version-server-old");
    testkit::wait_for_label(&mut harness, "Später");
    assert!(
        harness
            .query_by_label_contains("Dein Betreiber muss Gelabber aktualisieren")
            .is_some()
    );
    assert!(harness.query_by_label("Update herunterladen").is_none());
}

/// A server of a supported version, or one from before v0.15 that
/// names none: no notice.
#[test]
fn a_supported_or_unnamed_server_version_shows_nothing() {
    use egui_kittest::kittest::Queryable;
    for (version, config) in [
        (
            Some(gelabber_client::version::APP_VERSION),
            "app-version-same",
        ),
        (None, "app-version-none"),
    ] {
        let (_config, api, mut harness) = on_server_of_version(version, config);
        testkit::wait_for(&mut harness, "the login page", |h| {
            h.query_by_label("Anmelden").is_some()
        });
        testkit::eventually("the session answer", || {
            api.seen.lock().iter().any(|r| r == "GET /auth/session")
        });
        harness.run_steps(4);
        assert!(harness.query_by_label("Später").is_none(), "{version:?}");
    }
}

/// "Gelabber antwortet nicht" links to the status page the instance
/// names (`status_url` of `/public-pages.json`, GEL-308), in the
/// browser; without one there is no link.
#[test]
fn the_unanswered_session_check_links_to_the_status_page() {
    use egui_kittest::kittest::Queryable;
    use testkit::{FakeApi, Reply, launcher, wait_for_label};
    for (status_url, config) in [
        (
            Some("https://status.example.org/gelabber"),
            "app-status-link",
        ),
        (None, "app-status-none"),
    ] {
        let _config = crate::platform::paths::testing::TempConfig::new(config);
        let api = FakeApi::start(false, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::error(503, "upstream_unavailable")),
            ("GET", "/public-pages.json") => Some(Reply::json(
                serde_json::json!({"version": 1, "status_url": status_url}),
            )),
            _ => None,
        });
        let mut harness = launcher(&api, "/");
        wait_for_label(&mut harness, "Jetzt erneut versuchen");
        testkit::eventually("the public pages", || {
            harness
                .state_mut()
                .app()
                .expect("app")
                .client()
                .with_state(|s| s.public_pages.is_some())
        });
        harness.run_steps(2);
        let Some(status_url) = status_url else {
            assert!(harness.query_by_label("Status ansehen").is_none());
            continue;
        };
        let recording = crate::platform::open_testing::Recording::start();
        harness.get_by_label("Status ansehen").click();
        harness.run_steps(2);
        assert_eq!(recording.opened(), vec![status_url.to_owned()]);
    }
}

/// The operator's notice (GEL-308) shows once signed in, and `nt`
/// brings its removal and the next one at once.
#[test]
fn the_operator_notice_follows_the_gateway() {
    use egui_kittest::kittest::Queryable;
    use testkit::{FakeApi, Reply, launcher, wait_for};
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = crate::platform::paths::testing::TempConfig::new("app-operator-notice");
    let notice = |n: u128, kind: &str, text: &str| {
        serde_json::json!({
            "id": uuid::Uuid::from_u128(n), "kind": kind,
            "text_de": text, "text_en": "English",
            "starts_at": null, "ends_at": null,
            "published_at": "2026-12-12T10:00:00Z",
        })
    };
    let up = std::sync::Arc::new(parking_lot::Mutex::new(notice(
        1,
        "maintenance",
        "Heute Abend Wartung.",
    )));
    let answer = up.clone();
    let api = FakeApi::with_gateway(true, move |method, path, _| {
        (method == "GET" && path == "/notice")
            .then(|| Reply::json(serde_json::json!({"notice": *answer.lock()})))
    });
    let mut harness = launcher(&api, "/");
    wait_for(&mut harness, "the notice up at the start", |h| {
        h.query_by_label("Heute Abend Wartung.").is_some()
    });
    assert!(harness.query_by_label("Wartung").is_some());

    *up.lock() = serde_json::Value::Null;
    api.gateway.push(serde_json::json!({"op": "nt"}));
    wait_for(&mut harness, "the notice removed", |h| {
        h.query_by_label("Heute Abend Wartung.").is_none()
    });

    *up.lock() = notice(2, "outage", "Anrufe brechen ab.");
    api.gateway.push(serde_json::json!({"op": "nt"}));
    wait_for(&mut harness, "the next notice", |h| {
        h.query_by_label("Anrufe brechen ab.").is_some()
    });
    assert!(harness.query_by_label("Störung").is_some());
}

/// A server that no longer supports this version (`426
/// update_required`) gets one notice with the download link in place
/// of the pages, not an error per action (GEL-419).
#[test]
fn a_server_that_refuses_this_version_asks_for_an_update() {
    use egui_kittest::kittest::Queryable;
    use testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label};
    let _config = crate::platform::paths::testing::TempConfig::new("app-update-required");
    let api = FakeApi::start(true, |_, _, _| Some(Reply::error(426, "update_required")));
    let mut harness = launcher(&api, "/");
    // The heading "Update nötig" is painted; its button is in the tree.
    wait_for_label(&mut harness, "Update herunterladen");
    // Not the page for a server that does not answer.
    assert!(harness.query_by_label("Jetzt erneut versuchen").is_none());
    let recording = crate::platform::open_testing::Recording::start();
    harness.get_by_label("Update herunterladen").click();
    harness.run_steps(2);
    assert_eq!(
        recording.opened(),
        vec![crate::platform::update::latest_release_page()]
    );
    drop(recording);
    // A browser that does not start: the page says so (GEL-270).
    let _failing = crate::platform::open_testing::Recording::failing();
    harness.get_by_label("Update herunterladen").click();
    wait_for(&mut harness, "the toast", |h| {
        h.query_by_label_contains("Browser nicht geöffnet.")
            .is_some()
    });
}

/// The server settings with an unsaved name, from a server that refuses this
/// version once `refuses` is set.
fn unsaved_settings(
    refuses: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> (
    testkit::FakeApi,
    egui_kittest::Harness<'static, crate::Launcher>,
) {
    use testkit::{FakeApi, HOME, Reply, launcher, wait_for_label, wait_until_idle, workspace};
    let api = FakeApi::start(true, move |method, path, _| {
        if refuses.load(std::sync::atomic::Ordering::SeqCst) {
            return Some(Reply::error(426, "update_required"));
        }
        workspace(method, path)
    });
    let page = format!("/s/{HOME}/settings#server-settings-auftritt");
    let mut harness = launcher(&api, &page);
    wait_for_label(&mut harness, "Servername");
    wait_until_idle(&mut harness);
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    wait_for_label(&mut harness, "Nicht gespeichert");
    assert!(harness.state_mut().app().expect("the app").nav().unsaved());
    (api, harness)
}

/// GEL-134: the notice that replaced the settings has no question to ask, so
/// the window closes over what was unsaved there.
#[test]
fn the_window_closes_on_the_update_notice_after_an_unsaved_edit() {
    use crate::platform::{Page, Platform};
    use egui::{ViewportCommand, ViewportEvent, ViewportId};
    use testkit::{click_save, wait_for_label};
    let _config = crate::platform::paths::testing::TempConfig::new("app-update-unsaved");
    let refuses = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
    let (_api, mut harness) = unsaved_settings(refuses.clone());
    refuses.store(true, std::sync::atomic::Ordering::SeqCst);
    click_save(&mut harness);
    wait_for_label(&mut harness, "Update herunterladen");

    let app = harness.state_mut().app().expect("the app");
    let mut input = egui::RawInput::default();
    let root = input.viewports.entry(ViewportId::ROOT).or_default();
    root.events.push(ViewportEvent::Close);
    let mut platform = Platform::new(None);
    let mut out = egui::Context::default().run_ui(input, |ui| {
        platform.logic(ui.ctx(), Page::App(app));
    });
    out.textures_delta.clear();
    let commands = &out.viewport_output[&ViewportId::ROOT].commands;
    assert!(!commands.contains(&ViewportCommand::CancelClose));
}

/// GEL-134: neither does the page shown while the session is unknown.
#[test]
fn an_unknown_session_holds_nothing_unsaved() {
    let _config = crate::platform::paths::testing::TempConfig::new("app-unknown-unsaved");
    let (_api, mut harness) = unsaved_settings(std::sync::Arc::default());
    harness.state_mut().app().expect("the app").session = Session::new();
    harness.run_steps(2);
    let app = harness.state_mut().app().expect("the app");
    assert!(app.session.status == SessionStatus::Unknown);
    assert!(!app.nav_mut().holds_window());
}

/// The click on "Abmelden" runs in a frame whose page session is still
/// signed in. A refusal that the client has by the end of that frame
/// stays: only a sign-in the client has too ends it (GEL-369).
#[test]
fn a_refused_logout_outlasts_the_frame_of_its_click() {
    let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
    client.fail_op(
        "logout",
        gelabber_client::ApiError::network(gelabber_client::NetworkFault::Unreachable, "refused"),
    );
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        logout_failed(ui, &client, true);
    });
    output.textures_delta.clear();
    assert!(matches!(
        client.with_state(|s| s.op("logout").cloned()),
        Some(gelabber_client::OpState::Failed(_))
    ));
}

/// A sign-in the client has too ends a failed logout, as applySession
/// does.
#[test]
fn a_new_sign_in_ends_a_failed_logout() {
    use testkit::FakeApi;
    let api = FakeApi::start(true, |_, _, _| None);
    let client = gelabber_client::Client::new(&api.origin).unwrap();
    client.restore_session();
    testkit::eventually("the session", || {
        client.with_state(|s| matches!(s.session, gelabber_client::Session::Authenticated(_)))
    });
    client.fail_op(
        "logout",
        gelabber_client::ApiError::network(gelabber_client::NetworkFault::Unreachable, "refused"),
    );
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        logout_failed(ui, &client, true);
    });
    output.textures_delta.clear();
    // The client clears it on its runtime.
    testkit::eventually("the failure to go", || {
        client.with_state(|s| s.op("logout").is_none())
    });
}

/// The window shows the shell on its own session check, so the page can
/// load a server before the client's check answers. That answer names
/// the same account: what was loaded stays (no "Navigation wird geladen").
#[test]
fn the_clients_session_check_keeps_what_the_page_loaded() {
    use testkit::{FakeApi, HOME, workspace};
    let _config = crate::platform::paths::testing::TempConfig::new("app-session");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let client = gelabber_client::Client::new(&api.origin).unwrap();
    let home: uuid::Uuid = HOME.parse().unwrap();
    client.open_server(home);
    testkit::eventually("the server", || {
        client.with_state(|s| s.detail(home).is_some())
    });
    client.restore_session();
    testkit::eventually("the workspace", || {
        client.with_state(|s| s.servers_loaded && s.me().is_some())
    });
    assert!(
        client.with_state(|s| s.detail(home).is_some()),
        "the loaded server was thrown away"
    );
}
/// The directory's search lives in the address, and the page is for
/// signed-in people only.
#[test]
fn discover_keeps_its_search_in_the_location() {
    let l = Location::parse("/discover?q=rust&lang=en&topic=tech");
    assert_eq!(
        l.route,
        Route::Discover(crate::route::DiscoverSearch::new(
            Some("rust"),
            Some("en"),
            Some("tech")
        ))
    );
    assert_eq!(l.href(), "/discover?q=rust&lang=en&topic=tech");
    assert!(is_workspace(&l.route));
    let mut nav = Nav::new("/discover");
    nav.navigate_route(&Route::Discover(crate::route::DiscoverSearch::new(
        Some("film"),
        None,
        None,
    )));
    assert_eq!(nav.location().query("q"), Some("film"));
}

/// The session keeps `operator` next to the user (auth/session.ts): a
/// profile change keeps it, another account or a sign-out drops it.
#[test]
fn the_session_keeps_the_operator_flag() {
    let lena = serde_json::json!({"id": "a", "name": "Lena"});
    let mut session = Session::new();
    assert!(!session.operator());
    session.adopt(&serde_json::json!({"user": lena, "csrf_token": "x", "operator": true}));
    assert!(session.operator());
    session.adopt(&serde_json::json!({"user": {"id": "a", "name": "Lena B."}}));
    assert!(session.operator());
    session.adopt(&serde_json::json!({"user": {"id": "b", "name": "Tom"}}));
    assert!(!session.operator());
    session.adopt(&serde_json::json!({"user": lena, "operator": true}));
    session.adopt(&Value::Null);
    assert!(!session.operator());
    session.adopt(&serde_json::json!({"user": lena}));
    assert!(!session.operator());
    // An explicit `false` takes it away.
    session.adopt(&serde_json::json!({"user": lena, "operator": false}));
    assert!(!session.operator());
}

/// GEL-1114: a picture nobody answered for before the app was connected is
/// asked for again once it is.
#[test]
fn the_connection_brings_back_pictures_that_failed_without_it() {
    use crate::app::testkit::{FakeApi, Reply, account, eventually, launcher, lena};
    use crate::images::ImageState;
    use gelabber_client::GatewayStatus;
    use std::sync::atomic::{AtomicBool, Ordering};
    const URL: &str = "/api/avatars/late.png";
    let _config = crate::platform::paths::testing::TempConfig::new("late-picture");
    let (me, away) = (lena(), std::sync::Arc::new(AtomicBool::new(true)));
    let gone = away.clone();
    let api = FakeApi::with_gateway(true, move |method: &str, path: &str, _: &str| {
        if gone.load(Ordering::SeqCst) {
            return Some(Reply::error(503, "internal"));
        }
        if URL.strip_prefix("/api") == Some(path) {
            return Some(Reply::file(crate::images::tests::png(4, 4)));
        }
        account(&me, method, path)
    });
    let mut h = launcher(&api, "/");
    let ctx = h.ctx.clone();
    let images = h.state_mut().app().expect("the app").images.clone();
    eventually("the picture to fail", || {
        matches!(images.get(&ctx, URL), ImageState::Failed)
    });
    away.store(false, Ordering::SeqCst);
    eventually("the gateway to open", || {
        h.step();
        let app = h.state_mut().app().expect("the app");
        app.client()
            .with_state(|s| s.gateway == GatewayStatus::Open)
    });
    h.step();
    assert!(!matches!(images.get(&ctx, URL), ImageState::Failed));
    eventually("the picture to show", || {
        matches!(images.get(&ctx, URL), ImageState::Ready(_))
    });
}

/// GEL-1056: a hidden window draws no frames, and egui frees textures only
/// with one: a picture unseen for long leaves the graphics memory at once
/// all the same, also where the system does not say that the window is hidden
/// (Wayland, GEL-1100), and nothing asks for a frame. Without a connection it
/// stays, as it could not be loaded again.
#[test]
fn a_hidden_window_frees_the_pictures_it_drops() {
    use crate::app::testkit::{FakeApi, account, gpu, launcher, lena, wait_until_idle};
    const URL: &str = "/big.png";
    let _config = crate::platform::paths::testing::TempConfig::new("drop-unseen");
    let me = lena();
    let render = gpu();
    for (connected, minimized) in [(true, Some(true)), (true, None), (false, Some(true))] {
        let me = me.clone();
        let route = move |method: &str, path: &str, _: &str| account(&me, method, path);
        let api = if connected {
            FakeApi::with_gateway(true, route)
        } else {
            FakeApi::start(true, route)
        };
        let mut h = launcher(&api, "/");
        wait_until_idle(&mut h);
        let ctx = h.ctx.clone();
        let app = h.state_mut().app().expect("the app");
        app.images.put(&ctx, URL, [400, 300]);
        let id = app.images.peek(URL, crate::images::Fit::Full).unwrap().id();
        render.renderer.write().update_texture(
            &render.device,
            &render.queue,
            id,
            &egui::epaint::ImageDelta::full(
                egui::ColorImage::filled([400, 300], egui::Color32::GOLD),
                crate::images::PHOTO,
            ),
        );
        h.run_steps(3);
        ctx.input_mut(|i| {
            let window = i.raw.viewports.entry(egui::ViewportId::ROOT).or_default();
            window.minimized = minimized;
        });
        let asked = ctx.has_requested_repaint();
        let app = h.state_mut().app().expect("the app");
        let later = Instant::now() + std::time::Duration::from_secs(11 * 60);
        app.drop_unseen_pictures(&ctx, minimized.is_some(), later, Some(&render));
        let there = render.renderer.read().texture(&id).is_some();
        assert_eq!(there, !connected, "{connected} {minimized:?}");
        assert_eq!(ctx.has_requested_repaint(), asked);
    }
}
