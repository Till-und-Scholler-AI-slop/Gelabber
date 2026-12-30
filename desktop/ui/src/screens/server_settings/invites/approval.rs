//! "Beitritt nur mit Freigabe" (GEL-153, web pages/JoinApproval.tsx): the
//! owner's alone, whether or not the server is listed. The switches apply at
//! once, the question with the page's bar.

use egui::Ui;
use gelabber_client::{ApiError, Server, ServerPatch};
use gelabber_i18n::{server_settings as texts, servers};

use super::super::{Load, join_question};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::settings::controls;
use crate::task::{Pending, poll};
use crate::theme::space;

const PROMPT: &str = "join_request_prompt";

/// What the switches show, and the request that will make it so.
type Switching = ((bool, bool), Pending<Result<Server, ApiError>>);

/// The state, afresh on every visit.
#[derive(Default)]
pub(in super::super) struct JoinApproval {
    /// The question typed; `None` follows what the server holds.
    prompt: Option<String>,
    errors: FormErrors,
    save: Load<Server>,
    /// A switch on its way, and what both show meanwhile.
    switching: Option<Switching>,
}

impl JoinApproval {
    /// Hidden while joining needs no approval, what was typed does not
    /// count.
    pub(in super::super) fn unsaved(&self, server: &Server) -> bool {
        let saved = server.join_request_prompt.as_deref().unwrap_or_default();
        server.join_approval
            && self
                .prompt
                .as_ref()
                .is_some_and(|prompt| prompt.trim() != saved)
    }

    pub(in super::super) fn saving(&self) -> bool {
        self.save.is_some()
    }

    pub(in super::super) fn refusal(&self) -> Option<&str> {
        self.errors.form.as_deref()
    }

    pub(in super::super) fn discard(&mut self) {
        self.prompt = None;
        self.errors = FormErrors::default();
    }

    pub(in super::super) fn save(&mut self, app: &AppCtx, server: &Server) {
        let Some(prompt) = self.prompt.as_ref().map(|prompt| prompt.trim().to_owned()) else {
            return;
        };
        if let Some(code) = join_question::validate(&prompt) {
            let message = join_question::message(code).into();
            self.errors.set_fields(vec![(PROMPT, message)]);
            return;
        }
        self.errors = FormErrors::default();
        self.save = Some(patch(
            app,
            server,
            ServerPatch {
                join_request_prompt: Some(prompt),
                ..ServerPatch::default()
            },
        ));
    }

    pub(in super::super) fn poll(&mut self, app: &mut AppCtx, _server: &Server) {
        if let Some(result) = poll(&mut self.save) {
            match result {
                Ok(server) => {
                    app.client.server_saved(server);
                    self.prompt = None;
                }
                Err(error) => {
                    let failure = Failure::from_api(&error);
                    self.errors.from_failure(&failure, &[PROMPT]);
                    if let Some(code) = failure.fields.get(PROMPT) {
                        let message = join_question::message(code).into();
                        self.errors.fields.insert(PROMPT.into(), message);
                    }
                }
            }
        }
        if let Some((_, pending)) = &mut self.switching
            && let Some(result) = pending.take()
        {
            self.switching = None;
            match result {
                Ok(server) => app.client.server_saved(server),
                Err(e) => app
                    .toasts
                    .failure(servers::error_server_not_saved(), None, &e),
            }
        }
    }

    /// The switches and the question; true once Enter asks to save it.
    pub(super) fn section(&mut self, ui: &mut Ui, app: &AppCtx, server: &Server) -> bool {
        let saving = self.switching.is_some();
        let (mut approval, mut required) = match &self.switching {
            Some((shown, _)) => *shown,
            None => (server.join_approval, server.join_message_required),
        };
        let before = (approval, required);
        controls::switch_row(
            ui,
            "join-approval",
            controls::Named::new(texts::approval_label()).hint(texts::approval_hint()),
            &mut approval,
            saving,
        );
        let mut submitted = false;
        if approval {
            ui.add_space(space::S3);
            let saved = server.join_request_prompt.clone().unwrap_or_default();
            let mut prompt = self.prompt.clone().unwrap_or(saved);
            let (id, errors) = ("join-approval", &mut self.errors);
            let change = join_question::fields(ui, id, &mut prompt, &mut required, errors, PROMPT);
            if change.prompt {
                self.errors.clear_field(PROMPT);
                self.prompt = Some(prompt);
            }
            submitted = change.submitted;
        }
        if (approval, required) != before && !saving {
            let changes = ServerPatch {
                join_approval: (approval != before.0).then_some(approval),
                join_message_required: (required != before.1).then_some(required),
                ..ServerPatch::default()
            };
            self.switching = Some(((approval, required), patch(app, server, changes)));
        }
        submitted
    }
}

fn patch(
    app: &AppCtx,
    server: &Server,
    patch: ServerPatch,
) -> Pending<Result<Server, gelabber_client::ApiError>> {
    let http = app.client.http().clone();
    let id = server.id;
    Pending::spawn(app.client, async move {
        Ok(http.update_server(id, &patch).await?.server)
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_last, click_role, launcher, wait_for, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    type Harness = egui_kittest::Harness<'static, crate::Launcher>;

    const SWITCH: &str = "Beitritt nur mit Freigabe";
    const PROMPT: &str = "Frage an Anfragende";
    const DIRECT: &str = "Direkter Beitritt";

    /// Wohnzimmer with `approval` in its answers and two links; what a
    /// `PATCH` sent, which the server then holds.
    fn page(approval: Value) -> (Harness, Arc<Mutex<Vec<Value>>>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let kept = sent.clone();
        let held = Mutex::new(approval);
        let api = FakeApi::start(true, move |method, path, body| {
            let fill = |server: &mut Value| {
                for (field, value) in held.lock().as_object().expect("fields") {
                    server[field] = value.clone();
                }
            };
            let home = format!("/servers/{HOME}");
            let link = |code: &str, direct: bool| {
                json!({"code": code, "server_id": HOME, "created_by": HOME, "creator_name": "Kai",
                    "creator_avatar_url": null, "role_ids": [], "created_at": "2026-12-01T10:00:00Z",
                    "expires_at": null, "max_uses": null, "uses": 0, "admits_directly": direct})
            };
            if (method, path) == ("PATCH", home.as_str()) {
                let patch: Value = serde_json::from_str(body).ok()?;
                kept.lock().push(patch.clone());
                for (field, value) in patch.as_object()? {
                    held.lock()[field] = value.clone();
                }
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                fill(&mut server);
                return Some(Reply::json(server));
            }
            if path == format!("{home}/invites") {
                return Some(Reply::json(json!([link("aaa", true), link("bbb", false)])));
            }
            let mut reply = workspace(method, path)?;
            if path == "/servers" {
                fill(&mut reply.body[0]);
            } else if path == home {
                fill(&mut reply.body);
            }
            Some(reply)
        });
        let mut h = launcher(&api, &super::super::super::testing::at("einladungen"));
        wait_for(&mut h, "the page", |h| {
            h.query_all_by_label(SWITCH).next().is_some()
        });
        wait_until_idle(&mut h);
        (h, sent)
    }

    fn is_unsaved(h: &egui_kittest::Harness<'_, crate::Launcher>) -> bool {
        h.query_by_label("Nicht gespeichert").is_some()
    }

    fn flip(h: &mut Harness, label: &str) {
        h.query_all_by_role_and_label(Role::Switch, label)
            .last()
            .expect(label)
            .scroll_to_me();
        h.run_steps(4);
        click_last(h, Role::Switch, label);
        wait_until_idle(h);
    }

    /// The owner switches it on, which applies at once, asks a question with
    /// the page's bar, and sees which links let people in directly.
    #[test]
    fn the_owner_asks_for_approval() {
        let _config = TempConfig::new("join-approval");
        let off = json!({"join_approval": false, "join_request_prompt": null,
            "join_message_required": false});
        let (mut h, sent) = page(off);
        assert!(h.query_by_label(PROMPT).is_none());
        assert!(h.query_by_label(DIRECT).is_none());

        flip(&mut h, SWITCH);
        wait_for(&mut h, "the question", |h| {
            h.query_by_role_and_label(Role::TextInput, PROMPT).is_some()
        });
        assert_eq!(*sent.lock(), [json!({"join_approval": true})]);
        assert!(!is_unsaved(&h));
        flip(&mut h, "Nachricht erforderlich");
        assert_eq!(sent.lock()[1..], [json!({"join_message_required": true})]);

        h.get_by_role_and_label(Role::TextInput, PROMPT).focus();
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, PROMPT)
            .type_text("Woher kennst du uns?");
        wait_until_idle(&mut h);
        assert!(is_unsaved(&h));
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the save", |h| !is_unsaved(h));
        let expected = json!({"join_request_prompt": "Woher kennst du uns?"});
        assert_eq!(sent.lock()[2..], [expected]);
        let shown = h.get_by_role_and_label(Role::TextInput, PROMPT);
        let shown = shown.accesskit_node().value();
        assert_eq!(shown.as_deref(), Some("Woher kennst du uns?"));
        wait_for(&mut h, "the one link that admits", |h| {
            h.query_all_by_label_contains(DIRECT).count() == 1
        });
    }

    /// Off again, a question typed and not saved is no reason to ask.
    #[test]
    fn switched_off_it_forgets_the_question_typed() {
        let _config = TempConfig::new("join-approval-off");
        let on = json!({"join_approval": true, "join_request_prompt": "Woher?",
            "join_message_required": false});
        let (mut h, sent) = page(on);
        h.get_by_role_and_label(Role::TextInput, PROMPT).focus();
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, PROMPT)
            .type_text(" Und wer bist du?");
        wait_until_idle(&mut h);
        assert!(is_unsaved(&h));
        flip(&mut h, SWITCH);
        wait_for(&mut h, "the question gone", |h| {
            h.query_by_label(PROMPT).is_none()
        });
        assert!(!is_unsaved(&h));
        assert_eq!(*sent.lock(), [json!({"join_approval": false})]);
    }
}
