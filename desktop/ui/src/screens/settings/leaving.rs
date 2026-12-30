//! "Konto verlassen", at the end of the security page: deactivating
//! (GEL-287) and deleting the account (#519), with the servers it still
//! owns in the way (GEL-291). Red is for the last step in the dialog.

use std::collections::HashSet;

use egui::Ui;
use gelabber_client::{
    AccountClosed, ApiError, AuthProvider, DeleteConfirmation, Deletion, DeletionTerms, OpState,
    OwnedServer, Role, SignInMethods,
};
use gelabber_i18n::{account as texts, common, server_settings as server_texts};
use uuid::Uuid;

use super::controls::{self, RowButton, action_row};
use super::sign_in::{self, confirm_flow, dialog_error, reauth_note, signed_in_afresh};
use super::two_factor::StepUpCode;
use super::{op_pending, settled};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message, format_day};
use crate::screens::auth::oidc::{self, Flow, poll_flow};
use crate::screens::server_settings::transfer;
use crate::screens::server_settings::typed_name::{DeleteAnswer, DeleteDialog};
use crate::screens::shell::overlays::notify;
use crate::task::Pending;
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::{Button, ButtonVariant, Link, Modal, TextField};

/// The open dialog of one of the two rows.
#[derive(Default)]
pub struct State {
    closing: Option<CloseDialog>,
}

/// The texts of deactivating or deleting the account; the password, the
/// address and a fresh sign-in read the same for both.
struct Closing {
    title: &'static str,
    hint: &'static str,
    owned_lead: &'static str,
    confirm_title: &'static str,
    /// Exporting first is offered: deleting only.
    export: Option<&'static str>,
    submit: &'static str,
    submitting: &'static str,
}

impl Closing {
    fn of(closed: AccountClosed) -> Self {
        match closed {
            AccountClosed::Deactivated => Self {
                title: texts::deactivate_title(),
                hint: texts::deactivate_hint(),
                owned_lead: texts::deactivate_owned_lead(),
                confirm_title: texts::deactivate_confirm_title(),
                export: None,
                submit: texts::deactivate_submit(),
                submitting: texts::deactivate_deactivating(),
            },
            AccountClosed::Deleted => Self {
                title: texts::delete_title(),
                hint: texts::delete_hint(),
                owned_lead: texts::delete_owned_lead(),
                confirm_title: texts::delete_confirm_title(),
                export: Some(texts::delete_confirm_export()),
                submit: texts::delete_submit(),
                submitting: texts::delete_deleting(),
            },
        }
    }
}

/// What `GET /api/me/deletion` said, for a deletion (GEL-291).
enum Grace {
    Asking(Pending<Result<DeletionTerms, ApiError>>),
    Known(DeletionTerms),
    /// The read failed: the dialog says that everything goes, and the
    /// deletion asks for that.
    Unknown,
}

impl Grace {
    fn ask(app: &AppCtx) -> Self {
        let http = app.client.http().clone();
        Self::Asking(Pending::spawn(app.client, async move {
            http.deletion_terms().await
        }))
    }

    /// Takes the answer once it is in.
    fn poll(&mut self) {
        if let Self::Asking(pending) = self
            && let Some(answer) = pending.take()
        {
            *self = answer.map_or(Self::Unknown, Self::Known);
        }
    }

    /// The confirmation's lead; `None` until the terms are known.
    fn lead(&self) -> Option<String> {
        match self {
            Self::Asking(_) => None,
            Self::Known(terms) => Some(match terms.due_at.filter(|_| terms.grace_days > 0) {
                Some(due) => texts::delete_confirm_lead_grace(&format_day(due)),
                None => texts::delete_confirm_lead_now().to_owned(),
            }),
            Self::Unknown => Some(texts::delete_confirm_lead().to_owned()),
        }
    }

    /// The deletion as sent with `keep_messages` chosen; without the terms
    /// the dialog offered no choice and said that the messages go.
    fn deletion(&self, keep_messages: bool) -> Deletion {
        match self {
            Self::Known(terms) => Deletion {
                keep_messages,
                due: terms.due_at.filter(|_| terms.grace_days > 0),
            },
            Self::Asking(_) | Self::Unknown => Deletion {
                keep_messages: false,
                due: None,
            },
        }
    }
}

/// A step on one of the servers in the way of a deletion (GEL-291), drawn
/// in place of their list, which shows again without the server once it
/// is handed on or gone.
enum ServerStep {
    /// "Server übergeben", as in the server's settings.
    Transfer(Uuid, Box<transfer::Dialog>),
    /// "Server löschen" once its name is typed.
    Delete {
        server: OwnedServer,
        dialog: DeleteDialog,
    },
}

struct CloseDialog {
    closed: AccountClosed,
    value: String,
    code: StepUpCode,
    errors: FormErrors,
    /// The servers of a `409 owns_servers`, which outranks the list.
    refused: Option<Vec<OwnedServer>>,
    /// The API wants a fresh sign-in first: "Mit … bestätigen".
    reauth: bool,
    confirm: Option<Flow>,
    /// Servers whose detail was asked for, for their member count.
    asked: HashSet<Uuid>,
    /// A deletion's grace period (GEL-291); `None` when deactivating.
    grace: Option<Grace>,
    /// A deletion keeps the messages for the others, without the name
    /// (GEL-291): the default.
    keep_messages: bool,
    /// The server a deletion's dialog is handing on or deleting.
    step: Option<ServerStep>,
    /// Servers handed on or deleted from this dialog.
    resolved: HashSet<Uuid>,
}

/// What the open dialog is at after a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    Stay,
    Close,
    /// "Daten vorher exportieren".
    Export,
}

/// The two rows and the dialog of the one clicked. True when the account's
/// data should be exported first.
pub(super) fn group(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut State,
    methods: Option<&SignInMethods>,
) -> bool {
    controls::group_legend(ui, texts::leaving_title());
    for closed in [AccountClosed::Deactivated, AccountClosed::Deleted] {
        let texts = Closing::of(closed);
        let button = RowButton::new(texts.submit);
        let clicked = ui
            .push_id(closed.op_key(), |ui| {
                action_row(ui, texts.title, texts.hint, None, Some(button))
            })
            .inner;
        if clicked {
            s.closing = Some(CloseDialog {
                closed,
                value: String::new(),
                code: StepUpCode::new(methods),
                errors: FormErrors::default(),
                refused: None,
                reauth: false,
                confirm: None,
                asked: HashSet::new(),
                grace: (closed == AccountClosed::Deleted).then(|| Grace::ask(app)),
                keep_messages: true,
                step: None,
                resolved: HashSet::new(),
            });
        }
    }
    let Some(dialog) = &mut s.closing else {
        return false;
    };
    if let Some(grace) = &mut dialog.grace {
        grace.poll();
    }
    // Until the methods are known, ask for the password as before sign-in.
    let has_password = methods.is_none_or(|m| m.password);
    let provider = methods.and_then(sign_in::sign_in_provider);
    let listed: Vec<OwnedServer> = app.client.with_state(|st| {
        st.servers
            .iter()
            .filter(|v| v.role == Role::Owner)
            .map(|v| OwnedServer {
                id: v.id,
                name: v.name.clone(),
                member_count: None,
            })
            .collect()
    });
    // Without the servers handed on or deleted here; once none is left,
    // on to the confirmation.
    let owned = dialog
        .refused
        .clone()
        .or_else(|| (!listed.is_empty()).then_some(listed))
        .map(|mut list| {
            list.retain(|server| !dialog.resolved.contains(&server.id));
            list
        })
        .filter(|list| !list.is_empty() || dialog.resolved.is_empty());
    let next = match (&mut dialog.step, owned) {
        (Some(_), _) => {
            server_step(ui, app, dialog);
            Next::Stay
        }
        (None, Some(servers)) => owned_dialog(ui, app, dialog, &servers),
        (None, None) => confirm_dialog(ui, app, dialog, has_password, provider.as_ref()),
    };
    if next != Next::Stay {
        s.closing = None;
    }
    next == Next::Export
}

/// While the account owns servers: them, and "Schließen". Deactivating
/// leads to each one's settings; deleting hands it on or deletes it here
/// (GEL-291).
fn owned_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    dialog: &mut CloseDialog,
    servers: &[OwnedServer],
) -> Next {
    let ctx = ui.ctx().clone();
    let deleting = dialog.closed == AccountClosed::Deleted;
    let mut go = None;
    let mut step = None;
    let mut close = false;
    let wording = Closing::of(dialog.closed);
    let output = Modal::new(("account-owned", dialog.closed.op_key()), wording.title).show(
        &ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let width = ui.available_width();
            controls::paragraph(ui, wording.owned_lead, controls::HINT, theme.c.muted, width);
            ui.add_space(space::S2);
            for server in servers {
                // The list has no member count, and the transfer needs the
                // members; the server's own detail has both.
                // Its members, and whether anyone of them could take it.
                let detail = app.client.with_state(|st| {
                    st.detail(server.id)
                        .map(|d| (d.people() as u64, transfer::candidates(d).is_empty()))
                });
                let count = server
                    .member_count
                    .map(|n| n.max(0) as u64)
                    .or(detail.map(|(members, _)| members));
                if (count.is_none() || (deleting && detail.is_none()))
                    && dialog.asked.insert(server.id)
                {
                    app.client.refresh_server(server.id);
                }
                let hint = count.map(texts::delete_owned_members).unwrap_or_default();
                if !deleting {
                    let clicked = ui
                        .push_id(("owned", server.id), |ui| {
                            action_row(
                                ui,
                                &server.name,
                                &hint,
                                None,
                                Some(RowButton::new(texts::delete_owned_settings())),
                            )
                        })
                        .inner;
                    if clicked {
                        go = Some(server.id);
                    }
                    continue;
                }
                let nobody = detail.is_some_and(|(_, nobody)| nobody);
                let buttons = [
                    RowButton::new(server_texts::transfer_open())
                        .disabled_because(nobody.then(server_texts::transfer_no_member))
                        .disabled(detail.is_none() || nobody),
                    RowButton::new(server_texts::danger_delete())
                        .variant(ButtonVariant::DangerOutline),
                ];
                let clicked = ui
                    .push_id(("owned", server.id), |ui| {
                        controls::action_row_buttons(ui, &server.name, &[], &hint, None, &buttons)
                    })
                    .inner;
                match clicked {
                    Some(0) => {
                        step = Some(ServerStep::Transfer(
                            server.id,
                            Box::new(transfer::Dialog::search()),
                        ));
                    }
                    Some(_) => {
                        step = Some(ServerStep::Delete {
                            server: server.clone(),
                            dialog: DeleteDialog::default(),
                        });
                    }
                    None => {}
                }
            }
            crate::widgets::modal::footer(ui, |ui| {
                close = ui.add(Button::new(common::close())).clicked();
            });
        },
        None,
    );
    if let Some(id) = go {
        // The settings page goes to the section itself.
        app.nav
            .navigate(&format!("/s/{id}/settings#server-settings-gefahrenzone"));
        return Next::Close;
    }
    if step.is_some() {
        dialog.step = step;
    } else if close || output.close_requested {
        return Next::Close;
    }
    Next::Stay
}

/// The open [`ServerStep`]; back to the list once it closes, without the
/// server when it was handed on or deleted.
fn server_step(ui: &mut Ui, app: &mut AppCtx, dialog: &mut CloseDialog) {
    let ctx = ui.ctx().clone();
    let open = match &mut dialog.step {
        None => return,
        Some(ServerStep::Transfer(id, transfer)) => {
            let detail = app.client.with_state(|st| st.detail(*id).cloned());
            // The row's button waits for the detail; a server gone since
            // has nothing to hand on.
            let open = detail.is_some_and(|detail| transfer.show(&ctx, app, &detail));
            if !open && transfer.transferred() {
                dialog.resolved.insert(*id);
            }
            open
        }
        Some(ServerStep::Delete {
            server,
            dialog: ask,
        }) => {
            let key = format!("delete_server:{}", server.id);
            let pending = op_pending(app, &key);
            match app.client.with_state(|st| st.op(&key).cloned()) {
                // A refusal is the toast's ("Server nicht gelöscht."); the
                // step stays for another try.
                Some(OpState::Done) => {
                    app.client.clear_op(&key);
                    dialog.resolved.insert(server.id);
                    dialog.step = None;
                    return;
                }
                _ => {
                    if pending {
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    }
                    let label = pending.then_some(texts::delete_deleting());
                    match ask.show(&ctx, server.id, &server.name, label) {
                        DeleteAnswer::Asking => true,
                        DeleteAnswer::Cancelled => false,
                        DeleteAnswer::Confirmed => {
                            crate::screens::shell::leave_server(&ctx, app.client, server.id);
                            app.client.delete_server(server.id);
                            true
                        }
                    }
                }
            }
        }
    };
    if !open {
        dialog.step = None;
    }
}

/// "Konto deaktivieren?" or "Konto endgültig löschen?": the password, or
/// the address of an account without one; that path may first want a
/// fresh sign-in. A deletion says how long it waits and asks what becomes
/// of the messages (GEL-291).
fn confirm_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    dialog: &mut CloseDialog,
    has_password: bool,
    provider: Option<&AuthProvider>,
) -> Next {
    let ctx = ui.ctx().clone();
    let field = if has_password { "password" } else { "email" };
    let wording = Closing::of(dialog.closed);
    let key = dialog.closed.op_key();
    let pending = op_pending(app, key);
    // Answers.
    if let Some(Err(e)) = settled(app, key) {
        let failure = Failure::from_api(&e);
        dialog.code.note(&failure);
        if failure.code == "owns_servers" {
            dialog.errors = FormErrors::default();
            let servers = app.client.with_state(|st| st.owned_servers.clone());
            dialog.refused = Some(servers.unwrap_or_default());
            dialog.resolved.clear();
            return Next::Stay;
        } else if failure.code == "reauth_required" {
            dialog.errors = FormErrors::default();
            dialog.reauth = true;
        } else if failure
            .fields
            .get("email")
            .is_some_and(|code| code != "required")
        {
            // Any refusal of the address but "required": not this one.
            dialog
                .errors
                .set_fields(vec![("email", texts::delete_email_wrong().to_owned())]);
        } else {
            dialog.errors.from_failure(&failure, &[field, "code"]);
        }
    }
    if let Some(result) = poll_flow(&mut dialog.confirm) {
        match result {
            Ok(done) => {
                if signed_in_afresh(app, done) {
                    dialog.reauth = false;
                    dialog.errors = FormErrors::default();
                }
            }
            Err(error) => oidc::fail(&mut dialog.errors, &error, &[field]),
        }
    }
    let lead = match &dialog.grace {
        Some(grace) => grace.lead(),
        None => Some(texts::deactivate_confirm_lead().to_owned()),
    };
    // The terms first: the lead and the choice depend on them.
    let waiting = lead.is_none();
    let choose = matches!(dialog.grace, Some(Grace::Known(_)));
    let confirm_label = dialog.confirm.as_ref().map(Flow::label);
    let mut confirm = false;
    let mut export = false;
    let output = Modal::new(("close-account", key), wording.confirm_title)
        .dirty(!dialog.value.is_empty() || dialog.code.is_dirty())
        .show(
            &ctx,
            |ui| {
                let theme = Theme::of(ui.ctx());
                let width = ui.available_width();
                if let Some(lead) = &lead {
                    controls::paragraph(ui, lead, controls::HINT, theme.c.muted, width);
                    ui.add_space(20.0);
                }
                if choose {
                    messages_choice(ui, &mut dialog.keep_messages);
                    ui.add_space(20.0);
                }
                if let Some(first) = wording.export {
                    export = ui.add(Link::new(first).style(text::UI)).clicked();
                    ui.add_space(20.0);
                }
                let input = if has_password {
                    TextField::new("delete_password", &mut dialog.value)
                        .label(texts::delete_password())
                        .password()
                } else {
                    TextField::new("delete_email", &mut dialog.value)
                        .label(texts::delete_email())
                        .hint(Some(texts::delete_email_hint()))
                }
                .autofocus(true)
                .error(dialog.errors.field(field))
                .show(ui);
                if input.response.changed() {
                    dialog.errors.clear_field(field);
                }
                ui.add_space(20.0);
                let code = dialog.code.show(ui, &mut dialog.errors);
                if dialog.reauth {
                    confirm = reauth_note(ui, provider, confirm_label.as_deref());
                    ui.add_space(20.0);
                }
                dialog_error(ui, &dialog.errors);
                let mut out = (false, false);
                crate::widgets::modal::footer(ui, |ui| {
                    out.1 = ui
                        .add(
                            Button::new(wording.submit)
                                .danger()
                                .disabled(waiting)
                                .pending(pending.then_some(wording.submitting)),
                        )
                        .clicked();
                    out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                });
                (out.0, out.1 || input.submitted || code)
            },
            None,
        );
    let (cancel, submit) = output.inner;
    if export {
        return Next::Export;
    }
    if cancel || output.close_requested {
        return Next::Close;
    }
    if confirm && dialog.confirm.is_none() && provider.is_some() {
        dialog.errors = FormErrors::default();
        dialog.confirm = confirm_flow(&ctx, app, provider);
    }
    // `submitDeletion`: an empty field sends nothing, a deletion on its
    // way is not sent twice; a password as typed, an address trimmed.
    if submit && !pending && !waiting {
        let email = dialog.value.trim();
        let empty = if has_password {
            dialog.value.is_empty()
        } else {
            email.is_empty()
        };
        let mut fields = Vec::new();
        if empty {
            fields.push((field, field_message(field, "required")));
        }
        fields.extend(dialog.code.missing());
        if !fields.is_empty() {
            dialog.errors.set_fields(fields);
        } else {
            dialog.errors = FormErrors::default();
            let confirmation = if has_password {
                DeleteConfirmation::Password(dialog.value.clone())
            } else {
                DeleteConfirmation::Email(email.to_owned())
            };
            let code = dialog.code.sent();
            match &dialog.grace {
                Some(grace) => {
                    let deletion = grace.deletion(dialog.keep_messages);
                    app.client.delete_account(confirmation, code, deletion);
                }
                None => app.client.deactivate_account(confirmation, code),
            }
        }
    }
    dialog.errors.focus = None;
    // An answer arrives without input; the window looks again.
    if pending || waiting || dialog.confirm.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    Next::Stay
}

/// "Meine Nachrichten für andere behalten, ohne meinen Namen" or "Meine
/// Nachrichten auch löschen" (GEL-291).
fn messages_choice(ui: &mut Ui, keep: &mut bool) {
    let choices = [
        (true, texts::delete_messages_keep()),
        (false, texts::delete_messages_delete()),
    ];
    for (i, (value, label)) in choices.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(crate::theme::space::S2);
        }
        if notify::radio_card(ui, label, None, *keep == value, false) {
            *keep = value;
        }
    }
}
