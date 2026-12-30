//! "Weitergeben oder löschen", the owner's: the server as a template, to
//! someone else, or gone.

use egui::Ui;
use gelabber_client::ServerDetail;
use gelabber_i18n::server_settings as texts;

use super::rows::list_top;
use super::{State, template, transfer, typed_name};
use crate::app::AppCtx;
use crate::screens::settings::controls;
use crate::theme::space;
use crate::widgets::ButtonVariant;

#[derive(Default)]
pub(super) struct Handover {
    /// "Server übergeben", while its dialog is open.
    pub(super) transfer: Option<transfer::Dialog>,
    /// "Server löschen", while its dialog is open.
    deleting: Option<typed_name::DeleteDialog>,
}

impl Handover {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context, app: &mut AppCtx, detail: &ServerDetail) {
        if let Some(dialog) = &mut self.transfer
            && !dialog.show(ctx, app, detail)
        {
            self.transfer = None;
        }
        let server = detail.server.id;
        let Some(dialog) = &mut self.deleting else {
            return;
        };
        match dialog.show(ctx, server, &detail.server.name, None) {
            typed_name::DeleteAnswer::Asking => {}
            typed_name::DeleteAnswer::Cancelled => self.deleting = None,
            typed_name::DeleteAnswer::Confirmed => {
                self.deleting = None;
                crate::screens::shell::leave_server(ctx, app.client, server);
                app.client.delete_server(server);
                app.nav.replace("/");
            }
        }
    }
}

pub(super) fn section(ui: &mut Ui, app: &AppCtx, st: &mut State, detail: &ServerDetail) {
    super::part(ui, texts::section_template());
    template::section(ui, app, &mut st.template, detail.server.id);
    ui.add_space(space::S8);
    list_top(ui);
    let none = transfer::candidates(detail).is_empty();
    let hint = if none {
        texts::transfer_no_member()
    } else {
        texts::transfer_hint()
    };
    if controls::action_row(
        ui,
        texts::transfer_title(),
        hint,
        None,
        Some(controls::RowButton::new(texts::transfer_open()).disabled(none)),
    ) && !none
    {
        st.handover.transfer = Some(transfer::Dialog::search());
    }
    if controls::action_row(
        ui,
        texts::danger_delete(),
        texts::danger_owner_hint(),
        None,
        Some(
            controls::RowButton::new(texts::danger_delete()).variant(ButtonVariant::DangerOutline),
        ),
    ) {
        st.handover.deleting = Some(typed_name::DeleteDialog::default());
    }
}
