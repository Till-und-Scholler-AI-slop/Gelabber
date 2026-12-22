//! "Rollen vergeben" in the invite dialog (GEL-127, web InviteDialog.tsx
//! `InviteRoles`): the roles whoever joins through the link gets.

use std::collections::BTreeSet;

use egui::{Id, Role, Ui, Vec2};
use gelabber_client::{ServerRole, version};
use gelabber_i18n::servers;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::server_settings::{link_roles, roles};
use crate::task::Pending;
use crate::text;
use crate::theme::Theme;
use crate::widgets::announce;

/// About five rows; the rest scrolls inside the dialog.
const LIST_MAX: f32 = 200.0;

/// The list's state while the dialog is open.
#[derive(Default)]
pub struct InviteRoles {
    /// New members wait in this server (GEL-157); asked for once a role is
    /// checked.
    waits: Option<bool>,
    asking: Option<Pending<bool>>,
}

/// The roles the user may put on a link to `server`. None on a v0.29
/// server, which would leave them out without a word (remove in v0.31).
pub fn offered(app: &AppCtx, server: Uuid) -> Vec<ServerRole> {
    if !version::invite_roles(app.client.http().server_version().as_deref()) {
        return Vec::new();
    }
    let Some(me) = crate::screens::settings::me(app).map(|user| user.id) else {
        return Vec::new();
    };
    app.client.with_state(|s| {
        s.raw_detail(server)
            .map(|detail| link_roles(me, detail))
            .unwrap_or_default()
    })
}

impl InviteRoles {
    /// Draws the `offered` roles, those in `given` checked, and what giving
    /// them means. Returns the role whose box was pressed.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        app: &AppCtx,
        server: Uuid,
        offered: &[ServerRole],
        given: &BTreeSet<Uuid>,
    ) -> Option<Uuid> {
        let c = Theme::of(ui.ctx()).c;
        text::label(
            ui,
            &servers::invite_roles().to_uppercase(),
            text::CAPS,
            c.muted,
        );
        let mut pressed = None;
        egui::ScrollArea::vertical()
            .id_salt("invite-roles")
            .max_height(LIST_MAX)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let width = ui.available_width();
                for role in offered {
                    let row = roles::RoleRow {
                        name: &role.name,
                        color: role.color,
                        on: given.contains(&role.id),
                        locked: false,
                        inset: 0.0,
                        check: 20.0,
                        style: text::UI,
                    };
                    let id = Id::unique(("invite-role", role.id));
                    if row.show(ui, id, width).clicked() {
                        pressed = Some(role.id);
                    }
                }
            });
        if !given.is_empty() {
            // A role members pick does not spare them the wait (GEL-163).
            let counts = offered
                .iter()
                .any(|role| given.contains(&role.id) && !role.self_assignable);
            self.note(ui, app, server, counts);
        }
        pressed
    }

    fn note(&mut self, ui: &mut Ui, app: &AppCtx, server: Uuid, counts: bool) {
        if self.waits.is_none() && self.asking.is_none() {
            let http = app.client.http().clone();
            self.asking = Some(Pending::spawn(app.client, async move {
                http.server_safety(server).await.is_ok_and(|safety| {
                    safety.wait_minutes.is_some() || safety.min_account_age_days.is_some()
                })
            }));
        }
        if let Some(waits) = crate::task::poll(&mut self.asking) {
            self.waits = Some(waits);
        }
        let mut say = |line: &str| {
            let color = Theme::of(ui.ctx()).c.text;
            let read = text::label(ui, line, text::META, color);
            announce(&read, Role::Status, line);
        };
        say(servers::invite_roles_warning());
        if counts && self.waits == Some(true) {
            say(servers::invite_roles_no_wait());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role as A11y;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::Launcher;
    use crate::app::testkit::{
        FakeApi, HOME, Reply, STAMMGAESTE, click, click_role, launcher, lena, wait_for,
        wait_for_label, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const WARNING: &str = "Wer diesen Link hat, bekommt diese Rollen.";
    const NO_WAIT: &str = "Mitglieder mit einer Rolle haben keine Wartezeit.";

    /// Lena's server on an API of `version`, where new members wait
    /// `wait_minutes`; the bodies of the links made are kept.
    fn api(version: &'static str, wait_minutes: Option<u16>) -> (FakeApi, Arc<Mutex<Vec<Value>>>) {
        let made = Arc::new(Mutex::new(Vec::new()));
        let log = made.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let invites = format!("/servers/{HOME}/invites");
            match (method, path) {
                ("GET", "/auth/session") => Some(Reply::json(json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": version,
                }))),
                ("GET", at) if at == format!("{invites}/mine") => Some(Reply::json(json!([]))),
                ("GET", at) if at == format!("/servers/{HOME}/safety") => {
                    Some(Reply::json(json!({
                        "mention_limit": null, "blocked_name_words": [], "flagged_members": [],
                        "wait_minutes": wait_minutes, "min_account_age_days": null,
                    })))
                }
                ("POST", at) if at == invites => {
                    let body: Value = serde_json::from_str(body).expect("body");
                    let mut log = log.lock();
                    log.push(body.clone());
                    let roles = body.get("role_ids").cloned().unwrap_or(json!([]));
                    Some(Reply::json(json!({
                        "code": format!("neuerlink22{}", log.len()), "server_id": HOME,
                        "created_by": HOME, "created_at": "2026-12-01T12:00:00Z",
                        "expires_at": "2026-12-08T12:00:00Z", "max_uses": null, "uses": 0,
                        "creator_name": "Lena", "creator_avatar_url": null, "role_ids": roles,
                    })))
                }
                ("DELETE", at) if at.starts_with("/invites/") => Some(Reply::json(Value::Null)),
                ("GET", at) if at == format!("/servers/{HOME}") => {
                    let mut reply = workspace(method, path)?;
                    let mut picked = reply.body["roles"][1].clone();
                    picked["id"] = json!("00000000-0000-4000-8000-0000000000d3");
                    picked["name"] = json!("Spielrunde");
                    picked["self_assignable"] = json!(true);
                    reply.body["roles"].as_array_mut()?.push(picked);
                    Some(reply)
                }
                _ => workspace(method, path),
            }
        });
        (api, made)
    }

    /// The invite dialog with its options open.
    fn options(api: &FakeApi) -> Harness<'static, Launcher> {
        let mut h = launcher(api, &format!("/s/{HOME}"));
        wait_for_label(&mut h, "allgemein");
        crate::screens::shell::dialogs::open_invite(
            &h.ctx.clone(),
            HOME.parse().expect("id"),
            "Wohnzimmer",
        );
        wait_until_idle(&mut h);
        click(&mut h, "Link-Optionen ändern");
        wait_for_label(&mut h, "1 Stunde");
        h
    }

    #[test]
    fn a_checked_role_goes_on_the_link_with_a_warning() {
        let _config = TempConfig::new("invite-roles");
        let (api, made) = api("0.30.0", Some(10));
        let mut h = options(&api);
        assert!(api.asked(&format!("GET /api/servers/{HOME}/invites/mine?roles=true")));
        assert_eq!(made.lock().as_slice(), [json!({"expires_in_hours": 168})]);
        assert!(h.query_by_label(WARNING).is_none());
        click_role(&mut h, A11y::CheckBox, "Stammgäste");
        wait_for(&mut h, "the link with the role", |_| made.lock().len() == 2);
        assert_eq!(
            made.lock()[1],
            json!({"expires_in_hours": 168, "role_ids": [STAMMGAESTE]})
        );
        wait_for_label(&mut h, WARNING);
        wait_for_label(&mut h, NO_WAIT);
        wait_for(&mut h, "the plain link's revoke", |_| {
            api.saw("DELETE /invites/neuerlink221")
        });
    }

    #[test]
    fn nothing_is_said_of_a_wait_the_server_does_not_have() {
        let _config = TempConfig::new("invite-roles-no-wait");
        let (api, _made) = api("0.30.0", None);
        let mut h = options(&api);
        click_role(&mut h, A11y::CheckBox, "Moderation");
        wait_for_label(&mut h, WARNING);
        wait_for(&mut h, "the safety settings", |_| {
            api.saw(&format!("GET /servers/{HOME}/safety"))
        });
        wait_until_idle(&mut h);
        assert!(h.query_by_label(NO_WAIT).is_none());
    }

    /// Such a role does not count for the waiting period (GEL-163).
    #[test]
    fn a_role_members_pick_does_not_spare_them_the_wait() {
        let _config = TempConfig::new("invite-roles-picked");
        let (api, _made) = api("0.30.0", Some(10));
        let mut h = options(&api);
        click_role(&mut h, A11y::CheckBox, "Spielrunde");
        wait_for_label(&mut h, WARNING);
        wait_for(&mut h, "the safety settings", |_| {
            api.saw(&format!("GET /servers/{HOME}/safety"))
        });
        wait_until_idle(&mut h);
        assert!(h.query_by_label(NO_WAIT).is_none());
        click_role(&mut h, A11y::CheckBox, "Stammgäste");
        wait_for_label(&mut h, NO_WAIT);
    }

    /// It would make the link without the roles (remove in v0.31).
    #[test]
    fn a_v029_server_is_not_offered_the_option() {
        let _config = TempConfig::new("invite-roles-v029");
        let (api, _made) = api("0.29.0", None);
        let h = options(&api);
        assert!(h.query_by_label("ROLLEN VERGEBEN").is_none());
        assert!(
            h.query_by_role_and_label(A11y::CheckBox, "Stammgäste")
                .is_none()
        );
    }
}
