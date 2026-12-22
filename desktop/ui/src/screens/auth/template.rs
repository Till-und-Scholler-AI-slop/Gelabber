//! `/template/{code}` (GEL-142, web pages/TemplatePage.tsx): what a template
//! link holds, and one click to a server of one's own with it. The route
//! leads a signed-out visitor through the sign-in and back here.

use egui::Ui;
use gelabber_client::{ApiError, TemplatePreview};
use gelabber_i18n::{auth, common, servers as texts};

use super::{invite, layout, result_lines, wide_button};
use crate::app::AppCtx;
use crate::rules::{Failure, error_message, failure_message};
use crate::screens::layout_preview;
use crate::screens::server_settings::medium_date;
use crate::screens::shell::dialogs;
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::Button;

pub struct State {
    code: String,
    preview: Option<Result<TemplatePreview, Failure>>,
    load: Option<Pending<Result<TemplatePreview, ApiError>>>,
}

impl State {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            preview: None,
            load: None,
        }
    }

    fn load(&mut self, app: &AppCtx) {
        let (http, code) = (app.client.http().clone(), self.code.clone());
        self.load = Some(Pending::spawn(app.client, async move {
            http.template_preview(&code).await
        }));
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if s.preview.is_none() && s.load.is_none() {
        s.load(app);
    }
    if let Some(result) = poll(&mut s.load) {
        s.preview = Some(result.map_err(|e| Failure::from_api(&e)));
    }
    match &s.preview {
        None => invite::skeleton(ui, app),
        // A v0.29 server knows no templates: `not_found`. Remove in v0.31.
        Some(Err(failure))
            if ["template_invalid", "not_found"].contains(&failure.code.as_str()) =>
        {
            dead(ui, app);
        }
        Some(Err(failure)) => {
            let message = failure_message(failure, chrono::Utc::now());
            if failed(ui, app, &message, s.load.is_some()) {
                s.load(app);
            }
        }
        Some(Ok(preview)) => {
            loaded(ui, app, &s.code, preview);
            dialogs::show(ui, app);
        }
    }
}

fn loaded(ui: &mut Ui, app: &mut AppCtx, code: &str, preview: &TemplatePreview) {
    layout::frame(ui, app, "template", |ui, app| {
        layout::heading(ui, texts::template_title());
        layout::lead(ui, texts::template_lead());
        ui.add_space(space::S4);
        ui.scope(|ui| layout_preview::boxed(ui, &preview.layout));
        ui.add_space(space::S2);
        let updated = texts::template_updated(&medium_date(preview.updated_at));
        layout::message_lead(ui, &updated);
        ui.add_space(space::S6);
        let create = Button::new(texts::template_create())
            .primary()
            .large()
            .fill();
        if ui.add(create).clicked() {
            dialogs::open_from_template(ui.ctx(), code);
        }
        ui.add_space(space::S2);
        if wide_button(ui, common::cancel(), true) {
            app.nav.navigate("/");
        }
    });
}

/// The same for an unknown code, a deleted template and a blocked server.
fn dead(ui: &mut Ui, app: &mut AppCtx) {
    layout::frame(ui, app, "template-dead", |ui, app| {
        layout::heading(ui, texts::template_dead_title());
        result_lines(ui, &[(error_message("template_invalid"), false)]);
        ui.add_space(space::S6);
        if wide_button(ui, auth::invite_to_servers(), false) {
            app.nav.navigate("/");
        }
    });
}

/// True when the user wants to try again.
fn failed(ui: &mut Ui, app: &mut AppCtx, message: &str, reloading: bool) -> bool {
    let mut retry = false;
    layout::frame(ui, app, "template-error", |ui, app| {
        layout::heading(ui, texts::template_load_failed());
        layout::message_lead(ui, message);
        ui.add_space(space::S6);
        let button = Button::new(common::try_again())
            .primary()
            .large()
            .fill()
            .pending(reloading.then_some(common::loading()));
        retry = ui.add(button).clicked() && !reloading;
        ui.add_space(space::S2);
        if wide_button(ui, auth::invite_to_servers(), true) {
            app.nav.navigate("/");
        }
    });
    retry
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_role, film_night, launcher, wait_for_label, wait_for_path,
        wait_for_text, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const PAGE: &str = "/template/k7xm2pqrstuv";

    /// The page names every channel and role, marks what is limited, and
    /// makes a server from the link's code.
    #[test]
    fn a_template_link_shows_its_structure_and_makes_a_server() {
        let _config = TempConfig::new("template-page");
        let sent: Arc<Mutex<Option<Value>>> = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/templates/k7xm2pqrstuv") => Some(Reply::json(json!({
                "code": "k7xm2pqrstuv", "updated_at": "2026-12-01T12:00:00Z",
                "layout": film_night(),
            }))),
            ("POST", "/servers") => {
                *log.lock() = serde_json::from_str(body).ok();
                let detail = workspace("GET", &format!("/servers/{HOME}"))?.body;
                Some(Reply::status(201, detail))
            }
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, PAGE);
        for label in [
            "Servervorlage",
            "Leinwand",
            "allgemein",
            "regie, Nur für bestimmte Rollen",
            "Moderation: Nachrichten löschen",
            "Filmfans",
            "Stand vom 01.12.2026",
        ] {
            wait_for_label(&mut h, label);
        }
        click_role(&mut h, Role::Button, "Server aus dieser Vorlage erstellen");
        wait_for_label(&mut h, "Server erstellen");
        // The link has its structure: there is no layout to choose.
        assert!(!api.saw("GET /templates"));
        h.get_by_role_and_label(Role::TextInput, "Name").focus();
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, "Name")
            .type_text("Filmabend");
        h.run_steps(2);
        click_role(&mut h, Role::Button, "Erstellen");
        wait_for_path(&mut h, &format!("/s/{HOME}"));
        assert_eq!(
            *sent.lock(),
            Some(json!({"name": "Filmabend", "template": "k7xm2pqrstuv"}))
        );
    }

    /// Also on a v0.29 server, which has no such address (remove in v0.31).
    #[test]
    fn a_link_that_does_not_work_says_so() {
        let _config = TempConfig::new("template-dead");
        for (status, code) in [(410, "template_invalid"), (404, "not_found")] {
            let api = FakeApi::start(true, move |method, path, _| {
                if path.starts_with("/templates/") {
                    return Some(Reply::error(status, code));
                }
                workspace(method, path)
            });
            let mut h = launcher(&api, PAGE);
            wait_for_label(&mut h, "Zu deinen Servern");
            assert!(h.query_by_label("Erneut versuchen").is_none(), "{code}");
        }
    }

    #[test]
    fn without_a_session_the_sign_in_comes_first() {
        let _config = TempConfig::new("template-signed-out");
        let api = FakeApi::start(false, |_, _, _| None);
        let mut h = launcher(&api, PAGE);
        wait_for_text(&mut h, "Anmelden");
        let app = h.state_mut().app().expect("the app");
        assert_eq!(app.nav().location().redirect().as_deref(), Some(PAGE));
        assert!(!api.asked_starting("GET /api/templates/"));
    }
}
