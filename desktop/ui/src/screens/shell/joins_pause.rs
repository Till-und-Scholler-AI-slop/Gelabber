//! The banner while a server pauses every way in (GEL-157), over its pages
//! and its settings: "Beitritte pausiert bis 14:30" with "Fortsetzen". The
//! server sends the pause only to those who may resume it; a timed one is
//! gone at its end by the clock.

use chrono::Utc;
use egui::{Context, Rangef};
use gelabber_client::{JoinsPause, OpState};
use gelabber_i18n::servers;

use crate::app::AppCtx;
use crate::platform::update::{self, NoticeButton};
use crate::route::Route;
use crate::screens::chat::time::format_when;

/// Its place among the top notices.
const KEY: &str = "gelabber-joins-pause";
/// Below the shell's 52px header, as the other top notices.
const TOP: f32 = 52.0 + 8.0;
/// Between it and a notice above it.
const GAP: f32 = 8.0;

/// Shows the banner while the route's server pauses its ways in; a preview
/// of the server as a role (GEL-110) shows none.
pub fn banner(ctx: &Context, app: &mut AppCtx, route: &Route) {
    let (Route::Server(server) | Route::Channel(server, _) | Route::ServerSettings(server)) =
        *route
    else {
        return;
    };
    let now = app.client.http().server_now();
    let Some((pause, busy)) = app.client.with_state(|s| {
        if s.previewing(server) {
            return None;
        }
        let pause = JoinsPause::running(s.raw_server(server)?.joins_pause, now)?;
        let busy = matches!(
            s.op(&format!("resume_joins:{server}")),
            Some(OpState::Pending)
        );
        Some((pause, busy))
    }) else {
        return;
    };
    let text = match (pause.until, pause.dms) {
        (Some(end), dms) => {
            ctx.request_repaint_after((end - now).to_std().unwrap_or_default());
            let time = format_when(end, Utc::now());
            if dms {
                servers::joins_paused_until_dms(&time)
            } else {
                servers::joins_paused_until(&time)
            }
        }
        (None, false) => servers::joins_paused_open().to_owned(),
        (None, true) => servers::joins_paused_open_dms().to_owned(),
    };
    // Under the notices above it, as the operator's notice stacks.
    let middle = ctx.content_rect().center().x;
    let top = super::top_notices::bottom_over_others(ctx, Rangef::new(middle, middle), KEY)
        .map_or(TOP, |bottom| (bottom + GAP).max(TOP));
    let resume = [NoticeButton {
        label: servers::joins_resume(),
        primary: true,
        external: false,
    }];
    if update::paint_notice(ctx, KEY, top, &text, None, &resume, !busy).is_some() && !busy {
        app.client.resume_joins(server);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click, click_role, launcher, lena, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    /// [`workspace`] whose server carries `pause` as `joins_pause`, in the
    /// list entry and the detail.
    fn paused(
        pause: Arc<Mutex<Value>>,
    ) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
        move |method, path, _| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            let mut reply = workspace(method, path)?;
            match &mut reply.body {
                Value::Array(servers) => {
                    for server in servers {
                        server["joins_pause"] = pause.lock().clone();
                    }
                }
                server if path == format!("/servers/{HOME}") => {
                    server["joins_pause"] = pause.lock().clone();
                }
                _ => {}
            }
            Some(reply)
        }
    }

    /// GEL-157: the server menu pauses every way in for the length chosen,
    /// with new direct messages if asked; the banner says until when, and
    /// "Fortsetzen" resumes them.
    #[test]
    fn joins_are_paused_from_the_menu_and_resumed_from_the_banner() {
        let _config = TempConfig::new("joins-pause");
        let pause = Arc::new(Mutex::new(Value::Null));
        let sent = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let (state, log) = (pause.clone(), sent.clone());
        let inner = paused(pause.clone());
        let api = FakeApi::start(true, move |method, path, body| {
            if path == format!("/servers/{HOME}/joins-pause") {
                log.lock().push((method.to_owned(), body.to_owned()));
                if method == "PUT" {
                    let until = chrono::Utc::now() + chrono::Duration::hours(6);
                    *state.lock() = json!({"until": until, "dms": true});
                    return Some(Reply::json(state.lock().clone()));
                }
                *state.lock() = Value::Null;
                return Some(Reply::status(204, Value::Null));
            }
            inner(method, path, body)
        });
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut h, "allgemein");
        wait_until_idle(&mut h);
        assert!(h.query_by_label_contains("pausiert").is_none());
        click_role(&mut h, A11y::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut h, "Beitritte pausieren…");
        click(&mut h, "Beitritte pausieren…");
        wait_for_label(&mut h, "Beitritte pausieren");
        click_role(&mut h, A11y::RadioButton, "6 Stunden");
        click_role(
            &mut h,
            A11y::CheckBox,
            "Auch neue Direktnachrichten zwischen Mitgliedern pausieren, die nicht befreundet sind",
        );
        click_role(&mut h, A11y::Button, "Pausieren");
        wait_for(&mut h, "the pause", |_| !sent.lock().is_empty());
        assert_eq!(sent.lock()[0].0, "PUT");
        assert_eq!(
            serde_json::from_str::<Value>(&sent.lock()[0].1).unwrap(),
            json!({"hours": 6, "dms": true})
        );
        // The detail read again has the pause: the banner names its end.
        let until = pause.lock()["until"]
            .as_str()
            .and_then(|t| t.parse().ok())
            .expect("the end");
        let banner = format!(
            "Beitritte und neue Direktnachrichten pausiert bis {}",
            crate::screens::chat::time::format_when(until, chrono::Utc::now())
        );
        wait_for_label(&mut h, &banner);
        click(&mut h, "Fortsetzen");
        wait_for(&mut h, "the resume", |_| sent.lock().len() == 2);
        assert_eq!(sent.lock()[1].0, "DELETE");
        wait_for(&mut h, "the banner gone", |h| {
            h.query_by_label_contains("pausiert bis").is_none()
        });
    }

    /// GEL-157: a pause without an end says it runs until resumed, and
    /// whether new direct messages pause too; one whose end passed shows
    /// nothing.
    #[test]
    fn the_banner_says_how_long_the_pause_runs() {
        let ended = chrono::Utc::now() - chrono::Duration::minutes(1);
        for (pause, shown) in [
            (
                json!({"until": null, "dms": false}),
                Some("Beitritte pausiert, bis du sie fortsetzt"),
            ),
            (
                json!({"until": null, "dms": true}),
                Some("Beitritte und neue Direktnachrichten pausiert, bis du sie fortsetzt"),
            ),
            (json!({"until": ended, "dms": false}), None),
        ] {
            let _config = TempConfig::new("joins-pause-banner");
            let api = FakeApi::start(true, paused(Arc::new(Mutex::new(pause))));
            let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
            match shown {
                Some(text) => wait_for_label(&mut h, text),
                None => {
                    wait_for(&mut h, "the page", |h| {
                        h.query_all_by_label("Einladungen").next().is_some()
                    });
                    wait_until_idle(&mut h);
                    assert!(h.query_by_label_contains("pausiert").is_none());
                }
            }
        }
    }
}
