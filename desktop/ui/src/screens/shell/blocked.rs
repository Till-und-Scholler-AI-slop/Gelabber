//! A server an operator blocked (servers/BlockedServerNotice.tsx, #517):
//! its page says so and offers the one thing still possible there,
//! leaving it (members) or deleting it (the owner), through the server
//! settings' questions.

use egui::{Id, Rect, Ui, pos2};
use gelabber_client::{Role, Server};
use gelabber_i18n::{auth, server_settings as texts};

use crate::app::AppCtx;
use crate::screens::auth::layout;
use crate::screens::measure;
use crate::screens::server_settings::typed_name::{DeleteAnswer, DeleteDialog};
use crate::screens::settings::controls::{self, Confirm};
use crate::theme::{Theme, space};
use crate::widgets::field::mounted;
use crate::widgets::{Button, ButtonVariant};

/// The list entry of `server` when the list marks it blocked.
pub fn blocked(app: &AppCtx, server: uuid::Uuid) -> Option<Server> {
    app.client
        .with_state(|s| s.server(server).filter(|v| v.blocked).cloned())
}

/// The notice in the page column: `.lr-auth-card mx-auto my-10 w-full
/// max-w-sm` with the server's name, the reason and the action.
pub fn show(ui: &mut Ui, app: &mut AppCtx, page: Rect, server: &Server) {
    let ctx = ui.ctx().clone();
    let key = format!("blocked-leave:{}", server.id);
    let deleting = Id::unique(("gelabber-blocked-delete", server.id));
    let owner = server.role == Role::Owner;
    if mounted(&ctx, deleting.with("mounted")) {
        ctx.data_mut(|d| d.remove::<DeleteDialog>(deleting));
    }
    let mut dialog = ctx.data(|d| d.get_temp::<DeleteDialog>(deleting));
    let deletion = dialog
        .as_mut()
        .map(|dialog| dialog.show(&ctx, server.id, &server.name, None));
    let leave = controls::answer(&ctx, &key) == Some(true);
    if leave || deletion == Some(DeleteAnswer::Confirmed) {
        // Optimistic, as in the settings: the server is already off the rail.
        super::leave_server(&ctx, app.client, server.id);
        if leave {
            app.client.leave_server(server.id);
        } else {
            app.client.delete_server(server.id);
        }
        app.nav.replace("/");
        return;
    }
    if deletion == Some(DeleteAnswer::Cancelled) {
        dialog = None;
    }
    let width = page.width().min(384.0);
    let min = pos2(page.center().x - width / 2.0, page.top() + space::S10);
    layout::card_at(ui, app, min, width, |ui, app| {
        layout::heading(ui, &server.name);
        layout::lead(ui, auth::error_server_blocked());
        if let Some(block) = &server.block {
            // Only the owner got the mail to reply to (GEL-176).
            let muted = Theme::of(ui.ctx()).c.muted;
            measure::show(ui, app, block, owner, muted);
        }
        ui.add_space(space::S6);
        let label = if owner {
            texts::danger_delete()
        } else {
            texts::danger_leave()
        };
        if ui
            .add(
                Button::new(label)
                    .variant(ButtonVariant::DangerOutline)
                    .fill(),
            )
            .clicked()
        {
            if owner {
                dialog = Some(DeleteDialog::default());
            } else {
                controls::ask(
                    ui.ctx(),
                    Confirm::danger(
                        &key,
                        texts::danger_leave_title(&server.name),
                        None,
                        texts::danger_leave_confirm(),
                    ),
                );
            }
        }
    });
    ctx.data_mut(|d| {
        if let Some(dialog) = dialog {
            d.insert_temp(deleting, dialog);
        } else {
            d.remove::<DeleteDialog>(deleting);
        }
    });
    controls::show_confirm(ui.ctx());
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{click_last, click_role};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use crate::app::testkit::{FakeApi, HOME, LENA, Reply, launcher, wait_for, wait_for_label};
    use crate::platform::paths::testing::TempConfig;

    /// Wohnzimmer, blocked, with Lena as `role` and no `block`.
    fn blocked_api(role: &'static str) -> FakeApi {
        blocked_by(role, None)
    }

    /// [`blocked_api`] with the block's measure.
    fn blocked_by(role: &'static str, block: Option<serde_json::Value>) -> FakeApi {
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/servers") => {
                let mut server = serde_json::json!({
                    "id": HOME, "name": "Wohnzimmer", "owner_id": LENA, "icon_url": null,
                    "created_at": "2026-01-01T00:00:00Z", "role": role,
                    "default_notify_level": "all", "afk_timeout_s": 900,
                    "description": "", "join_approval": false, "join_message_required": false,
                    "role_choice": false, "needs_rules": false,
                    "adult": false, "adult_notice": false, "channel_notices": [],
                    "permissions": [], "member_permissions": [], "blocked": true
                });
                if let Some(block) = &block {
                    server["block"] = block.clone();
                }
                Some(Reply::json(serde_json::json!([server])))
            }
            ("GET", p) if p == format!("/servers/{HOME}") => {
                Some(Reply::error(403, "server_blocked"))
            }
            ("DELETE", p) if p == format!("/servers/{HOME}") => {
                Some(Reply::status(204, serde_json::Value::Null))
            }
            _ => None,
        })
    }

    /// The server's page is the notice; the owner deletes it once its
    /// name is typed, as in the settings.
    #[test]
    fn a_blocked_server_opens_to_its_notice() {
        let _config = TempConfig::new("blocked-owner");
        let api = blocked_api("owner");
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Server löschen");
        assert!(harness.query_by_label("Server verlassen").is_none());
        click_role(&mut harness, Role::Button, "Server löschen");
        wait_for_label(&mut harness, "Server „Wohnzimmer“ endgültig löschen?");
        let name = "Name des Servers zur Bestätigung";
        wait_for(&mut harness, "the name field's focus", |h| {
            h.query_by_role_and_label(Role::TextInput, name)
                .is_some_and(|n| n.is_focused())
        });
        harness
            .get_by_role_and_label(Role::TextInput, name)
            .type_text("Wohnzimmer");
        harness.run_steps(2);
        click_last(&mut harness, Role::Button, "Server löschen");
        let delete = format!("DELETE /servers/{HOME}");
        wait_for(&mut harness, "the delete", |_| api.saw(&delete));
    }

    /// A member is offered to leave. Without a measure there are no lines
    /// under the notice.
    #[test]
    fn a_member_of_a_blocked_server_may_leave() {
        let _config = TempConfig::new("blocked-member");
        let api = blocked_api("member");
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Server verlassen");
        harness.get_by_role_and_label(Role::Button, "Server verlassen");
        assert!(harness.query_by_label("Server löschen").is_none());
        assert!(
            harness
                .query_by_label_contains("Wende dich an den Betreiber")
                .is_none()
        );
    }

    const REVIEW: &str =
        "Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.";

    /// The owner reads why, until when, whom to contact (the address, a
    /// link) and how to ask for a review (GEL-176).
    #[test]
    fn the_owner_reads_the_block_s_reason_end_and_contact() {
        use chrono::{Local, Timelike};
        let _config = TempConfig::new("blocked-owner-measure");
        let api = blocked_by(
            "owner",
            Some(serde_json::json!({"reason": "Spam im Verzeichnis",
                "until": "2027-01-31T12:00:00Z", "contact": "mailto:abuse@example.org"})),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Grund: Spam im Verzeichnis");
        let until: chrono::DateTime<chrono::Utc> = "2027-01-31T12:00:00Z".parse().unwrap();
        let local = until.with_timezone(&Local);
        harness.get_by_label(&format!(
            "Bis 31. Januar 2027 um {:02}:{:02}",
            local.hour(),
            local.minute()
        ));
        harness.get_by_label("Wende dich an den Betreiber: abuse@example.org");
        harness.get_by_label(REVIEW);
        let recording = crate::platform::open_testing::Recording::start();
        click_role(&mut harness, Role::Link, "abuse@example.org");
        assert_eq!(recording.opened(), ["mailto:abuse@example.org"]);
    }

    /// A member reads the contact's URL but no review line: the mail went
    /// to the owner.
    #[test]
    fn a_member_reads_the_contact_but_no_review_line() {
        let _config = TempConfig::new("blocked-member-measure");
        let api = blocked_by(
            "member",
            Some(serde_json::json!({"reason": "Spam", "until": null,
                "contact": "https://example.org/abuse"})),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Grund: Spam");
        harness.get_by_label("Wende dich an den Betreiber: https://example.org/abuse");
        assert!(harness.query_by_label_contains("Bis ").is_none());
        assert!(harness.query_by_label(REVIEW).is_none());
        let recording = crate::platform::open_testing::Recording::start();
        click_role(&mut harness, Role::Link, "https://example.org/abuse");
        assert_eq!(recording.opened(), ["https://example.org/abuse"]);
    }

    /// Without a contact the line points to the instance's imprint; a
    /// block from before v0.20 has no reason, one without end no date.
    #[test]
    fn without_a_contact_the_imprint() {
        let _config = TempConfig::new("blocked-imprint");
        let api = blocked_by(
            "owner",
            Some(serde_json::json!({"reason": null, "until": null, "contact": null})),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Wende dich an den Betreiber: Impressum");
        assert!(harness.query_by_label_contains("Grund:").is_none());
        assert!(harness.query_by_label_contains("Bis ").is_none());
        let recording = crate::platform::open_testing::Recording::start();
        click_role(&mut harness, Role::Link, "Impressum");
        assert_eq!(recording.opened(), [format!("{}/de/impressum", api.origin)]);
    }
}
