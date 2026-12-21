//! "Serverprofil bearbeiten" (GEL-91, web ServerProfileDialog.tsx): the
//! name the user goes by in one server, in place of their account's name
//! there. Empty uses the account's name. Every member may set it; in a
//! timeout the server refuses, and the dialog says so.

use egui::{Ui, vec2};
use gelabber_client::{OpState, SERVER_NICKNAME_MAX};
use gelabber_i18n::{common, servers as texts};
use uuid::Uuid;

use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::rules;
use crate::widgets::{Button, Modal, TextField};

/// The nickname as it is typed.
pub struct Edit {
    pub server: Uuid,
    text: String,
    /// The account's name, shown while the field is empty.
    account: String,
    error: Option<String>,
    /// Saving was asked from this dialog, so the operation's end is its own.
    sent: bool,
}

fn op(server: Uuid) -> String {
    format!("server_nickname:{server}")
}

/// Opens the dialog on the nickname the account has in `server`.
pub fn open(ctx: &egui::Context, app: &AppCtx, server: Uuid) {
    let (text, account) = app.client.with_state(|s| {
        let me = s.me();
        let own = me.and_then(|me| {
            s.detail(server)?
                .members
                .iter()
                .find(|m| m.user_id == me.id)
        });
        (
            own.and_then(|m| m.nickname.clone()).unwrap_or_default(),
            me.map(|me| me.name.clone()).unwrap_or_default(),
        )
    });
    let edit = Edit {
        server,
        text,
        account,
        error: None,
        sent: false,
    };
    state::with(ctx, |s| s.dialog = Some(Dialog::ServerProfile(edit)));
}

/// The refused nickname's text, as the web words it.
fn refused(code: &str) -> &'static str {
    match code {
        "too_long" => texts::server_profile_too_long(),
        "reserved" => texts::server_profile_reserved(),
        _ => texts::server_profile_invalid(),
    }
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &AppCtx, edit: &mut Edit) -> bool {
    let ctx = ui.ctx().clone();
    let state = app.client.with_state(|s| s.op(&op(edit.server)).cloned());
    let pending = edit.sent && matches!(state, Some(OpState::Pending));
    if edit.sent {
        match state {
            Some(OpState::Done) => {
                app.client.clear_op(op(edit.server));
                return false;
            }
            Some(OpState::Failed(e)) => {
                edit.error = Some(match e.field("nickname") {
                    Some(code) => refused(code).to_owned(),
                    None => e.said().to_owned(),
                });
                edit.sent = false;
            }
            _ => {}
        }
    }
    let mut done = false;
    let output = Modal::new(
        ("server-profile-dialog", edit.server),
        texts::server_profile_title(),
    )
    .show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            let field = TextField::new("server-nickname", &mut edit.text)
                .label(texts::server_profile_label())
                .hint(Some(texts::server_profile_hint()))
                .placeholder(&edit.account)
                .error(edit.error.as_deref())
                // The dialog's one field carries its errors too.
                .alert(true)
                .autofocus(true)
                .char_limit(SERVER_NICKNAME_MAX)
                .show(ui);
            if field.response.changed() {
                edit.error = None;
            }
            let mut submit = field.submitted;
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    submit |= ui
                        .add(
                            Button::new(common::save())
                                .primary()
                                .pending(pending.then_some(texts::server_profile_saving())),
                        )
                        .clicked();
                    done = ui.add(Button::new(common::cancel()).ghost()).clicked();
                },
            );
            if submit && !pending {
                // Empty clears it, as the server reads it.
                let code = (!edit.text.trim().is_empty())
                    .then(|| rules::validate_name(&edit.text))
                    .flatten();
                match code {
                    Some(code) => edit.error = Some(refused(code).to_owned()),
                    None => {
                        app.client
                            .set_server_nickname(edit.server, edit.text.clone());
                        edit.sent = true;
                    }
                }
            }
        },
        None,
    );
    !(output.close_requested || done)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, LENA, Reply, click, click_role, launcher, lena, wait_for, wait_for_label,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    const ENTRY: &str = "Serverprofil bearbeiten";

    /// Lena's session on a server of `version`.
    fn session(version: &str) -> Reply {
        Reply::json(json!({
            "user": lena(), "csrf_token": "csrf", "operator": false,
            "server_version": version
        }))
    }

    /// The server's menu, opened from its name.
    fn menu(h: &mut Harness<'_, Launcher>) {
        wait_for_label(h, "allgemein");
        click_role(h, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(h, "Servereinstellungen");
    }

    /// A v0.28 server keeps no nickname per server, so its menu does not
    /// offer one; a v0.29 server's does (remove in v0.30).
    #[test]
    fn only_a_server_that_keeps_nicknames_offers_the_server_profile() {
        for (version, offered) in [("0.28.0", false), ("0.29.0", true)] {
            let _config = TempConfig::new("server-profile-version");
            let api = FakeApi::start(true, move |method, path, _| {
                if (method, path) == ("GET", "/auth/session") {
                    return Some(session(version));
                }
                workspace(method, path)
            });
            let mut h = launcher(&api, &format!("/s/{HOME}"));
            menu(&mut h);
            assert_eq!(h.query_by_label(ENTRY).is_some(), offered, "{version}");
        }
    }

    /// GEL-91: the dialog sends the nickname trimmed, stays open on a
    /// refusal with the reason at the field, and closes once it is kept.
    #[test]
    fn the_server_profile_saves_the_nickname() {
        let _config = TempConfig::new("server-profile-save");
        let bodies: Arc<Mutex<Vec<Value>>> = Arc::default();
        let seen = bodies.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) != ("PATCH", &*format!("/servers/{HOME}/members/me")) {
                return workspace(method, path);
            }
            let body: Value = serde_json::from_str(body).unwrap();
            let mut seen = seen.lock();
            seen.push(body.clone());
            Some(match seen.len() {
                1 => Reply::status(
                    422,
                    json!({"error": "validation_failed", "message": "validation_failed",
                           "fields": {"nickname": "reserved"}}),
                ),
                _ => Reply::json(body),
            })
        });
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        menu(&mut h);
        click(&mut h, ENTRY);
        wait_for(&mut h, "the dialog's field", |h| {
            h.query_by_role_and_label(Role::TextInput, "Spitzname")
                .is_some()
        });
        h.get_by_role_and_label(Role::TextInput, "Spitzname")
            .type_text(" Chef (Operator) ");
        h.run_steps(2);
        click_role(&mut h, Role::Button, "Speichern");
        wait_for_label(
            &mut h,
            "Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten.",
        );
        assert_eq!(bodies.lock()[0], json!({"nickname": "Chef (Operator)"}));

        // Kept the second time: the dialog closes, and Lena's row in the
        // server carries the nickname.
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the dialog closed", |h| {
            h.query_by_role_and_label(Role::TextInput, "Spitzname")
                .is_none()
        });
        assert_eq!(bodies.lock().len(), 2);
        let client = h.state_mut().app().expect("the app").client().clone();
        let kept = client.with_state(|s| {
            let detail = s.detail(HOME.parse().unwrap())?;
            detail
                .members
                .iter()
                .find(|m| m.user_id.to_string() == LENA)?
                .nickname
                .clone()
        });
        assert_eq!(kept.as_deref(), Some("Chef (Operator)"));
    }

    /// Emptied, the field asks for the account's name back: `null`.
    #[test]
    fn an_empty_server_profile_clears_the_nickname() {
        let _config = TempConfig::new("server-profile-clear");
        let bodies: Arc<Mutex<Vec<Value>>> = Arc::default();
        let seen = bodies.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("PATCH", &*format!("/servers/{HOME}/members/me")) {
                seen.lock().push(serde_json::from_str(body).unwrap());
                return Some(Reply::status(
                    403,
                    json!({"error": "timed_out", "message": "x"}),
                ));
            }
            workspace(method, path)
        });
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        menu(&mut h);
        click(&mut h, ENTRY);
        wait_for(&mut h, "the dialog's field", |h| {
            h.query_by_role_and_label(Role::TextInput, "Spitzname")
                .is_some()
        });
        h.get_by_role_and_label(Role::TextInput, "Spitzname")
            .type_text("   ");
        h.run_steps(2);
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the save", |_| !bodies.lock().is_empty());
        assert_eq!(bodies.lock()[0], json!({"nickname": null}));
        // In a timeout the server refuses, and the dialog says so.
        wait_for_label(&mut h, gelabber_i18n::auth::error_timed_out());
        assert!(
            h.query_by_role_and_label(Role::TextInput, "Spitzname")
                .is_some()
        );
    }
}
