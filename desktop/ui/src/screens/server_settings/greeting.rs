//! "Regeln und Begrüßung": the rules, the text over the overview, and the
//! line that says who joined.

use egui::Ui;
use gelabber_client::{ChannelKind, OpState, Permission, ServerDetail};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::rules::Rules;
use super::{safety, server_text};
use crate::app::AppCtx;
use crate::screens::settings::controls;
use crate::theme::space;

#[derive(Default)]
pub(super) struct Greeting {
    rules_text: server_text::Form,
    rules: Rules,
    welcome_text: server_text::Form,
    /// The channel of the welcome messages picked, until the server
    /// answered.
    pick: Option<Option<Uuid>>,
}

impl Greeting {
    pub(super) fn unsaved(&self) -> bool {
        self.rules_text.unsaved() || self.welcome_text.unsaved()
    }

    pub(super) fn saving(&self) -> bool {
        self.rules_text.saving() || self.welcome_text.saving()
    }

    pub(super) fn refusal(&self) -> Option<&str> {
        self.rules_text
            .refusal()
            .or_else(|| self.welcome_text.refusal())
    }

    pub(super) fn discard(&mut self) {
        self.rules_text.discard();
        self.welcome_text.discard();
    }

    pub(super) fn save(&mut self, app: &AppCtx, detail: &ServerDetail) {
        let server = detail.server.id;
        self.rules_text.save(app, server, &server_text::RULES);
        self.welcome_text.save(app, server, &server_text::WELCOME);
    }

    pub(super) fn poll(&mut self, _ui: &Ui, app: &AppCtx, server: Uuid) {
        self.rules_text.poll(app, &server_text::RULES, server);
        self.welcome_text.poll(app, &server_text::WELCOME, server);
    }

    pub(super) fn section(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let saved = detail.rules.as_ref().map_or("", |rules| &rules.text);
        self.rules_text
            .show(ui, app, detail, &server_text::RULES, saved);
        self.rules.show(ui, app, detail);
        ui.add_space(space::S8);
        let saved = detail.welcome.as_ref().map_or("", |w| w.text.as_str());
        self.welcome_text
            .show(ui, app, detail, &server_text::WELCOME, saved);
        ui.add_space(space::S6);
        welcome_messages(ui, app, &mut self.pick, detail);
    }
}

/// Whether a line in a text channel says who joined, and which channel
/// (GEL-138), saved as they are picked.
fn welcome_messages(
    ui: &mut Ui,
    app: &mut AppCtx,
    pick: &mut Option<Option<Uuid>>,
    detail: &ServerDetail,
) {
    let server = &detail.server;
    let op = format!("system_channel:{}", server.id);
    let saving = app
        .client
        .with_state(|st| matches!(st.op(&op), Some(OpState::Pending)));
    if !saving {
        *pick = None;
    }
    let current = pick.unwrap_or(server.system_channel_id);
    let channels = || {
        let all = detail.channels.iter();
        all.filter(|c| c.kind == ChannelKind::Text)
    };
    // Switched on, it starts with a channel that new members see.
    let first = channels()
        .find(|c| !c.limited)
        .or_else(|| channels().next())
        .map(|c| c.id);
    let editable = !saving && server.can(Permission::ManageServer);
    let hint = match first {
        Some(_) => texts::welcome_hint(),
        None => texts::welcome_no_channel(),
    };
    let mut on = current.is_some();
    let mut choice = current;
    let disabled = !editable || (current.is_none() && first.is_none());
    if controls::switch_row(
        ui,
        "welcome",
        controls::Named::new(texts::welcome_label()).hint(hint),
        &mut on,
        disabled,
    ) {
        choice = first.filter(|_| on);
    } else if let Some(id) = current {
        let chosen = channels().find(|c| c.id == id);
        let mut options = Vec::new();
        if chosen.is_none() {
            options.push((id.to_string(), texts::afk_hidden().to_owned()));
        }
        options.extend(channels().map(|c| (c.id.to_string(), c.name().to_owned())));
        let note = chosen
            .filter(|c| c.limited)
            .map(|_| texts::welcome_limited());
        let label = (texts::welcome_channel_label(), note);
        let mut picked = id.to_string();
        ui.add_enabled_ui(editable, |ui| {
            safety::labelled_select(ui, ("welcome", "channel"), label, &options, &mut picked)
        });
        choice = picked.parse().ok();
    }
    if choice != current {
        *pick = Some(choice);
        app.client.set_system_channel(server.id, choice);
    }
}
