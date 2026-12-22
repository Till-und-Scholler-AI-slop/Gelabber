//! "Regeln" (GEL-160, web pages/RulesSettings.tsx): the text, whether
//! members have to accept it, and for the owner "Alle erneut fragen".

use egui::Ui;
use gelabber_client::{OpState, Role, Rules, ServerDetail};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::server_text::{self, RULES};
use crate::app::AppCtx;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::theme::space;
use crate::widgets::{Button, InlineStatus};

#[derive(Default)]
pub(super) struct Section {
    text: server_text::Form,
    /// The requirement picked, until the server answered.
    pick: Option<bool>,
    /// How "Alle erneut fragen" went.
    status: Status,
}

impl Section {
    pub(super) fn unsaved(&self) -> bool {
        self.text.unsaved()
    }

    pub(super) fn show(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let rules = detail.rules.as_ref().and_then(Option::as_ref);
        controls::column(ui, 560.0, |ui| {
            let saved = rules.map_or("", |rules| rules.text.as_str());
            self.text.show(ui, app, detail, &RULES, saved);
            let Some(rules) = rules else {
                return;
            };
            ui.add_space(space::S5);
            self.requirement(ui, app, detail.server.id, rules);
            if rules.required && detail.server.role == Role::Owner {
                ui.add_space(space::S3);
                self.ask_again(ui, app, detail.server.id);
            }
        });
    }

    fn requirement(&mut self, ui: &mut Ui, app: &AppCtx, server: Uuid, rules: &Rules) {
        let saving = pending(app, &format!("rules_required:{server}"));
        if !saving {
            self.pick = None;
        }
        let mut on = self.pick.unwrap_or(rules.required);
        if controls::switch_row_open(
            ui,
            "rules-required",
            texts::rules_required_label(),
            Some(texts::rules_required_hint()),
            &mut on,
            saving,
        ) {
            self.pick = Some(on);
            app.client.set_rules_required(server, on);
        }
    }

    fn ask_again(&mut self, ui: &mut Ui, app: &AppCtx, server: Uuid) {
        let op = format!("ask_rules_again:{server}");
        if app
            .client
            .with_state(|s| matches!(s.op(&op), Some(OpState::Done)))
        {
            app.client.clear_op(op.clone());
            self.status.success(ui, texts::rules_asked_again());
        }
        if controls::answer(ui.ctx(), &op) == Some(true) {
            self.status.clear();
            app.client.ask_rules_again(server);
        }
        let asking = pending(app, &op);
        controls::row(ui, 12.0, 32.0, |ui| {
            let label = texts::rules_ask_again();
            let button = Button::new(label).small().pending(asking.then_some(label));
            if ui.add(button).clicked() && !asking {
                controls::ask(
                    ui.ctx(),
                    Confirm {
                        key: op,
                        title: texts::rules_ask_again_title().into(),
                        message: Some(texts::rules_ask_again_message().into()),
                        label: label.into(),
                        neutral: true,
                        moderation: None,
                    },
                );
            }
            if let Some((message, tone)) = self.status.current(ui) {
                ui.add(InlineStatus::new(Some(&message), tone));
            }
        });
    }
}

fn pending(app: &AppCtx, op: &str) -> bool {
    app.client
        .with_state(|s| matches!(s.op(op), Some(OpState::Pending)))
}
