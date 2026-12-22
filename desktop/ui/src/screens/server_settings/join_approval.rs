//! "Neue Mitglieder brauchen eine Freigabe" (GEL-153, web
//! pages/JoinApproval.tsx) in the settings section "Einladungen": the
//! owner's alone, whether or not the server is listed.

use egui::Ui;
use gelabber_client::{Server, ServerPatch};
use gelabber_i18n::{common, server_settings as texts};

use super::{Load, form_actions, join_question};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::auth::form_error;
use crate::screens::settings::controls::{self, Status};
use crate::task::{Pending, poll};
use crate::theme::space;

const PROMPT: &str = "join_request_prompt";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Form {
    approval: bool,
    /// The question to who asks to join, empty for none.
    prompt: String,
    required: bool,
}

impl Form {
    fn of(server: &Server) -> Self {
        Self {
            approval: server.join_approval.unwrap_or_default(),
            prompt: server.join_request_prompt.clone().unwrap_or_default(),
            required: server.join_message_required,
        }
    }

    /// What a save sends, `None` for nothing. The question's fields are
    /// hidden while it is off, so what was typed there does not count.
    fn changes(&self, saved: &Self) -> Option<ServerPatch> {
        let prompt = self.prompt.trim();
        let patch = ServerPatch {
            join_approval: (self.approval != saved.approval).then_some(self.approval),
            join_request_prompt: (self.approval && prompt != saved.prompt)
                .then(|| prompt.to_owned()),
            join_message_required: (self.approval && self.required != saved.required)
                .then_some(self.required),
            ..ServerPatch::default()
        };
        (patch != ServerPatch::default()).then_some(patch)
    }
}

/// The form's state, afresh on every visit.
#[derive(Default)]
pub(super) struct JoinApproval {
    /// The draft; `None` follows what the server holds.
    form: Option<Form>,
    errors: FormErrors,
    save: Load<Server>,
    status: Status,
}

impl JoinApproval {
    pub(super) fn unsaved(&self, server: &Server) -> bool {
        let changes = |form: &Form| form.changes(&Form::of(server));
        self.form.as_ref().and_then(changes).is_some()
    }
}

pub(super) fn show(ui: &mut Ui, app: &AppCtx, s: &mut JoinApproval, server: &Server) {
    let mut answer = None;
    if let Some(result) = poll(&mut s.save) {
        match result {
            Ok(server) => {
                app.client.server_saved(server.clone());
                answer = Some(server);
                s.form = None;
                s.status.success(ui, common::saved());
            }
            Err(error) => {
                let failure = Failure::from_api(&error);
                s.errors.from_failure(&failure, &[PROMPT]);
                if let Some(code) = failure.fields.get(PROMPT) {
                    let message = join_question::message(code).into();
                    s.errors.fields.insert(PROMPT.into(), message);
                }
            }
        }
    }
    // The caller's copy is from before this frame.
    let server = answer.as_ref().unwrap_or(server);
    let saved = Form::of(server);
    let mut form = s.form.clone().unwrap_or_else(|| saved.clone());
    let mut edited = controls::switch_row_open(
        ui,
        "join-approval",
        texts::approval_label(),
        Some(texts::approval_hint()),
        &mut form.approval,
        false,
    );
    if form.approval {
        ui.add_space(space::S3);
        let error = s.errors.field(PROMPT);
        let (prompt, required) = (&mut form.prompt, &mut form.required);
        let change = join_question::fields(ui, "join-approval", prompt, required, error);
        if change.prompt {
            s.errors.clear_field(PROMPT);
        }
        edited |= change.prompt || change.required;
        ui.add_space(space::S5);
    }
    form_error(ui, &s.errors);
    let changes = form.changes(&saved);
    let saving = s.save.is_some();
    let pressed = form_actions::show(ui, changes.is_some(), saving, &mut s.status);
    if edited {
        s.status.clear();
    }
    if pressed.reset {
        s.errors = FormErrors::default();
        s.form = None;
        return;
    }
    if pressed.save
        && !saving
        && let Some(patch) = changes
    {
        let invalid = form.approval.then(|| join_question::validate(&form.prompt));
        if let Some(code) = invalid.flatten() {
            let message = join_question::message(code).into();
            s.errors.set_fields(vec![(PROMPT, message)]);
        } else {
            s.status.clear();
            s.errors = FormErrors::default();
            let http = app.client.http().clone();
            let id = server.id;
            s.save = Some(Pending::spawn(app.client, async move {
                let saved = http.update_server(id, &patch).await?;
                Ok(saved.server)
            }));
        }
    }
    s.form = (form != saved).then_some(form);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_last, click_role, launcher, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    type Harness = egui_kittest::Harness<'static, crate::Launcher>;

    const SWITCH: &str = "Neue Mitglieder brauchen eine Freigabe";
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
                    "creator_avatar_url": null, "created_at": "2026-12-01T10:00:00Z",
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
        let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
        h.set_size(egui::vec2(1280.0, 1400.0));
        wait_for_label(&mut h, "Servername");
        click_role(&mut h, Role::Link, "Einladungen");
        wait_until_idle(&mut h);
        (h, sent)
    }

    /// Einladungen's Speichern: the second, after Allgemein's.
    fn save(h: &mut Harness) {
        let buttons = h.query_all_by_role_and_label(Role::Button, "Speichern");
        let button = buttons.into_iter().nth(1).expect("Speichern");
        button.click();
        h.run_steps(2);
    }

    fn is_unsaved(h: &egui_kittest::Harness<'_, crate::Launcher>) -> bool {
        h.query_by_label("Zurücksetzen").is_some()
    }

    /// The owner switches it on with a question, without the directory, and
    /// sees which links let people in directly.
    #[test]
    fn the_owner_asks_for_approval() {
        let _config = TempConfig::new("join-approval");
        let off = json!({"join_approval": false, "join_request_prompt": null,
            "join_message_required": false});
        let (mut h, sent) = page(off);
        assert!(h.query_by_label(PROMPT).is_none());
        assert!(h.query_by_label(DIRECT).is_none());

        click_last(&mut h, Role::Switch, SWITCH);
        wait_for_label(&mut h, PROMPT);
        assert!(is_unsaved(&h));
        h.get_by_role_and_label(Role::TextInput, PROMPT).focus();
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, PROMPT)
            .type_text("Woher kennst du uns?");
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Switch, "Nachricht erforderlich");
        wait_until_idle(&mut h);
        save(&mut h);
        wait_for(&mut h, "the save", |h| !is_unsaved(h));
        let expected = json!({"join_approval": true, "join_message_required": true,
            "join_request_prompt": "Woher kennst du uns?"});
        assert_eq!(*sent.lock(), [expected]);
        let shown = h.get_by_role_and_label(Role::TextInput, PROMPT);
        let shown = shown.accesskit_node().value();
        assert_eq!(shown.as_deref(), Some("Woher kennst du uns?"));
        wait_for(&mut h, "the one link that admits", |h| {
            h.query_all_by_label(DIRECT).count() == 1
        });
    }

    /// Off again, only the switch goes out: what was typed in the hidden
    /// fields does not.
    #[test]
    fn switched_off_it_sends_the_switch_alone() {
        let _config = TempConfig::new("join-approval-off");
        let on = json!({"join_approval": true, "join_request_prompt": "Woher?",
            "join_message_required": false});
        let (mut h, sent) = page(on);
        click_role(&mut h, Role::Switch, "Nachricht erforderlich");
        click_last(&mut h, Role::Switch, SWITCH);
        wait_for(&mut h, "the question gone", |h| {
            h.query_by_label(PROMPT).is_none()
        });
        save(&mut h);
        wait_for(&mut h, "the save", |h| !is_unsaved(h));
        assert_eq!(*sent.lock(), [json!({"join_approval": false})]);
    }

    /// Remove in v0.31.
    #[test]
    fn a_v029_server_offers_no_approval() {
        let _config = TempConfig::new("join-approval-v029");
        let (h, _) = page(json!({}));
        assert!(h.query_by_label(SWITCH).is_none());
    }
}
