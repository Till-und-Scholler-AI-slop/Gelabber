//! "Rollen vergeben" in the invite dialog (GEL-127, web InviteDialog.tsx
//! `InviteRoles`): the roles whoever joins through the link gets.

use std::collections::BTreeSet;

use egui::{Id, Role, Ui, Vec2};
use gelabber_client::ServerRole;
use gelabber_i18n::servers;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::server_settings::{link_roles, roles};
use crate::text;
use crate::theme::Theme;
use crate::widgets::announce;

/// About five rows; the rest scrolls inside the dialog.
const LIST_MAX: f32 = 200.0;

/// The roles the user may put on a link to `server`.
pub fn offered(app: &AppCtx, server: Uuid) -> Vec<ServerRole> {
    let Some(me) = crate::screens::settings::me(app).map(|user| user.id) else {
        return Vec::new();
    };
    app.client.with_state(|s| {
        s.raw_detail(server)
            .map(|detail| link_roles(me, detail))
            .unwrap_or_default()
    })
}

/// Draws the `offered` roles, those in `given` checked, and what giving
/// them means. Returns the role whose box was pressed.
pub fn show(ui: &mut Ui, offered: &[ServerRole], given: &BTreeSet<Uuid>) -> Option<Uuid> {
    let c = Theme::of(ui.ctx()).c;
    text::label(ui, servers::invite_roles(), text::GROUP, c.muted);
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
        let line = servers::invite_roles_warning();
        let read = text::label(ui, line, text::META, c.text);
        announce(&read, Role::Status, line);
    }
    pressed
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
        FakeApi, HOME, Reply, STAMMGAESTE, click, click_role, launcher, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const WARNING: &str = "Wer diesen Link hat, bekommt diese Rollen.";

    /// Lena's server, and the bodies of the links made.
    fn api() -> (FakeApi, Arc<Mutex<Vec<Value>>>) {
        let made = Arc::new(Mutex::new(Vec::new()));
        let log = made.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let invites = format!("/servers/{HOME}/invites");
            match (method, path) {
                ("GET", at) if at == format!("{invites}/mine") => Some(Reply::json(json!([]))),
                ("POST", at) if at == invites => {
                    let body: Value = serde_json::from_str(body).expect("body");
                    let mut log = log.lock();
                    log.push(body.clone());
                    let roles = body.get("role_ids").cloned().unwrap_or(json!([]));
                    Some(Reply::json(json!({
                        "code": format!("neuerlink22{}", log.len()), "server_id": HOME,
                        "created_by": HOME, "created_at": "2026-12-01T12:00:00Z",
                        "expires_at": "2026-12-08T12:00:00Z", "max_uses": null, "uses": 0,
                        "creator_name": "Lena", "creator_avatar_url": null, "role_ids": roles, "admits_directly": false,
                    })))
                }
                ("DELETE", at) if at.starts_with("/invites/") => Some(Reply::json(Value::Null)),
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
        let (api, made) = api();
        let mut h = options(&api);
        assert!(api.asked(&format!("GET /api/servers/{HOME}/invites/mine")));
        assert_eq!(made.lock().as_slice(), [json!({"expires_in_hours": 168})]);
        assert!(h.query_by_label(WARNING).is_none());
        click_role(&mut h, A11y::CheckBox, "Stammgäste");
        wait_for(&mut h, "the link with the role", |_| made.lock().len() == 2);
        assert_eq!(
            made.lock()[1],
            json!({"expires_in_hours": 168, "role_ids": [STAMMGAESTE]})
        );
        wait_for_label(&mut h, WARNING);
        wait_for(&mut h, "the plain link's revoke", |_| {
            api.saw("DELETE /invites/neuerlink221")
        });
    }
}
