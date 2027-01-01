//! "Freund hinzufügen" (#563): someone's username or friend code, and the
//! user's own link with its QR code (GEL-285); and the requests they sent.

use egui::{Align, Layout, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{ApiError, FriendAction, FriendTarget, OpState};
use gelabber_i18n::{chat as chat_texts, friends as t};

use super::friends::{RowPerson, pending_op, person_row, refresh};
use super::overlays::{self, ConfirmAction, Question};
use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::username;
use crate::widgets::{
    Button, ButtonVariant, IconButton, Modal, TextField, copy_button, hairline_h, menu, modal, qr,
};

/// The QR code's side.
const QR: f32 = 112.0;

#[derive(Default)]
pub struct Form {
    typed: String,
    /// The field's error, from the last answer.
    error: Option<String>,
    /// `friend_send` failures seen when the form last sent.
    failures: u64,
    sending: bool,
}

/// "Freund hinzufügen".
pub fn open(ctx: &egui::Context) {
    state::with(ctx, |s| s.dialog = Some(Dialog::AddFriend(Form::default())));
}

/// A friend code's link (`/friend/<code>`, GEL-285): the dialog with `code`
/// in its field, for the person to send.
pub fn open_code(ctx: &egui::Context, code: &str) {
    let form = Form {
        typed: code.to_owned(),
        ..Form::default()
    };
    state::with(ctx, |s| s.dialog = Some(Dialog::AddFriend(form)));
}

/// "Gesendete Anfragen".
pub fn open_sent(ctx: &egui::Context) {
    state::with(ctx, |s| s.dialog = Some(Dialog::SentRequests));
}

/// Whom `typed` names: a username holds no dash and no space, so either
/// makes it a friend code. A code typed without its dash goes as a username,
/// which the server reads too.
fn target(typed: &str) -> FriendTarget {
    let typed = typed.trim();
    if typed.contains(|c: char| c == '-' || c.is_whitespace()) {
        FriendTarget::Code(typed.to_owned())
    } else {
        FriendTarget::Username(username::normalise(typed))
    }
}

/// The dialog; false once it closes.
pub(super) fn dialog(ui: &mut Ui, app: &mut AppCtx, form: &mut Form) -> bool {
    let ctx = ui.ctx().clone();
    let (op, failures) = app.client.with_state(|s| {
        (
            s.op("friend_send").cloned(),
            s.failures.get("friend_send").copied().unwrap_or(0),
        )
    });
    let pending = matches!(op, Some(OpState::Pending));
    if form.sending && !pending {
        form.sending = false;
        match &op {
            // The toast says to whom.
            Some(OpState::Done) => return false,
            Some(OpState::Failed(error)) if failures != form.failures => {
                form.error = typed_error(error);
            }
            _ => {}
        }
    }
    let output = Modal::new("add-friend", t::add_title())
        .covered(overlays::is_open(&ctx))
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let before = form.typed.clone();
                let out = TextField::new("friend-code", &mut form.typed)
                    .label(t::add_label())
                    .hint(Some(t::add_hint()))
                    .error(form.error.as_deref())
                    .autofocus(true)
                    .char_limit(64)
                    .show(ui);
                if form.typed != before {
                    form.error = None;
                }
                ui.add_space(space::S5);
                own_link(ui, app);
                let blank = form.typed.trim().is_empty();
                let button = Button::new(t::add_submit())
                    .primary()
                    .needs(!blank)
                    .disabled(pending);
                let pressed = modal::buttons(ui, button, None);
                if (pressed.main.clicked() || out.submitted) && !pending && !blank {
                    submit(app, form, failures);
                }
                pressed.cancel.clicked()
            },
            None,
        );
    !(output.inner || output.close_requested)
}

fn submit(app: &AppCtx, form: &mut Form, failures: u64) {
    let target = target(&form.typed);
    // Each lookup counts against a limit: none for what cannot be one.
    let invalid = match &target {
        FriendTarget::Username(username) => username::validate(username),
        _ => None,
    };
    form.error = invalid.map(|code| crate::rules::field_message("username", code));
    if invalid.is_none() {
        form.sending = true;
        form.failures = failures;
        app.client.send_friend_request(target);
    }
}

fn typed_error(error: &ApiError) -> Option<String> {
    let ApiError::Api { fields, .. } = error else {
        return None;
    };
    ["username", "code"].iter().find_map(|field| {
        let code = fields.get(field)?.as_str()?;
        Some(crate::rules::field_message(field, code))
    })
}

/// "Dein Freundescode": the code, its link to copy and the QR code of it;
/// a new code is in the menu.
fn own_link(ui: &mut Ui, app: &mut AppCtx) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    refresh(ui, "friend_code", || app.client.load_friend_code());
    let (code, regenerating) = app
        .client
        .with_state(|s| (s.friend_code.clone(), s.op("friend_code_new").cloned()));
    let link = code
        .as_deref()
        .map(|code| app.client.http().friend_link(code));
    let width = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    hairline_h(ui.painter(), &theme, line.x_range(), line.center().y);
    ui.add_space(space::S5);
    let (area, _) = ui.allocate_exact_size(vec2(width, QR), Sense::hover());
    let side = Rect::from_min_size(pos2(area.right() - QR, area.top()), egui::Vec2::splat(QR));
    if let Some(link) = &link
        && let Ok(code) = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium)
    {
        qr::qr_code_at(ui, side, &code, t::code_qr_label());
    }
    let left = Rect::from_min_max(area.min, pos2(side.left() - space::S4, area.bottom()));
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left)
            .layout(Layout::top_down(Align::Min)),
    );
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut read = |text: &str, style, color| {
        let block = Block::single(&ui, text, style, color);
        let (at, response) = ui.allocate_exact_size(block.size(), Sense::hover());
        block.paint(ui.painter(), at.min);
        crate::widgets::announce(&response, egui::Role::Label, text);
        ui.add_space(space::S1);
    };
    read(t::code_title(), text::UI, c.muted);
    match code.as_deref() {
        Some(code) => read(code, text::PAGE, c.text),
        None => read(t::code_loading(), text::BODY, c.muted),
    }
    ui.add_space(space::S2);
    let row = vec2(ui.available_width(), control::MD);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = space::S1;
        if let Some(link) = &link {
            copy_button(ui, t::code_copy_link(), link, ButtonVariant::Secondary);
        }
        let more = ui.add(IconButton::new(Icon::More, chat_texts::row_more_label()));
        let new = menu(ui, &more, |ui| {
            menu::entry(ui, None, t::code_regenerate())
                .clicked()
                .then_some(())
        });
        if new.is_some() && !matches!(regenerating, Some(OpState::Pending)) {
            overlays::ask(
                ui.ctx(),
                Question {
                    title: t::code_regenerate_confirm().to_owned(),
                    message: Some(t::code_regenerate_hint().to_owned()),
                    label: t::code_regenerate().to_owned(),
                    neutral: true,
                    action: ConfirmAction::RegenerateFriendCode,
                },
            );
        }
    });
}

/// "Gesendete Anfragen", each with "Zurückziehen"; false once it closes.
pub(super) fn sent_dialog(ui: &mut Ui, app: &mut AppCtx) -> bool {
    let ctx = ui.ctx().clone();
    let sent: Vec<_> = app.client.with_state(|s| {
        let list = s.friends.iter().flat_map(|f| &f.outgoing);
        list.map(|request| request.user.clone()).collect()
    });
    let output = Modal::new("sent-requests", t::sent_title()).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width();
            if sent.is_empty() {
                let c = Theme::of(ui.ctx()).c;
                controls::read_paragraph(
                    ui,
                    "sent-empty",
                    egui::Role::Label,
                    t::sent_empty(),
                    text::BODY,
                    c.muted,
                    width,
                );
            }
            for person in &sent {
                let action = FriendAction::Withdraw;
                let under = format!("@{}", person.username);
                let row = RowPerson {
                    id: person.id,
                    name: &person.name,
                    style: person.style.clone(),
                    avatar_url: person.avatar_url.as_deref(),
                    under: Some(&under),
                    ..RowPerson::default()
                };
                let withdraw = Button::new(t::action_withdraw())
                    .small()
                    .ghost()
                    .disabled(pending_op(app, &action.op(person.id)));
                if person_row(ui, app, &row, Vec::new(), vec![withdraw], width).is_some() {
                    app.client.friend_action(action, person.id);
                }
            }
        },
        None,
    );
    !output.close_requested
}
