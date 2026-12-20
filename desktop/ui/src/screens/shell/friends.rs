//! `/d/friends` and `/d/requests` (#563, web/src/friends/FriendsPage.tsx
//! and RequestsPage.tsx): the friend list (all · pending · add, with the
//! user's own friend code) and the incoming message requests.

use std::time::Duration;

use egui::{Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    DirectMessage, FriendAction, FriendList, FriendPerson, FriendTarget, OpState,
};
use gelabber_i18n::friends as t;

use super::common::{self, line, paint_mid};
use super::overlays::{self, ConfirmAction, Question};
use crate::app::AppCtx;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::username;
use crate::widgets::{Avatar, AvatarSize, Button, TextField, hairline_h, load_error};
use uuid::Uuid;

/// The page body's width (`.friends-page__body`).
const MEASURE: f32 = 640.0;
const ROW: f32 = 56.0;
/// The list is read again this often while it is on screen: online dots
/// come with the list, not live.
const REFRESH: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    All,
    Pending,
    Add,
}

fn tab_id() -> Id {
    Id::unique("friends-tab")
}

/// "Freund hinzufügen", "Freundescode eingeben": the friends page with
/// "Hinzufügen" open.
pub fn open_add(ctx: &egui::Context, nav: &mut crate::app::Nav) {
    ctx.data_mut(|d| d.insert_temp(tab_id(), Tab::Add));
    nav.navigate(&crate::route::Route::Friends.path());
}

/// Reads `op` again once it is older than [`REFRESH`] on this page.
fn refresh(ui: &Ui, key: &'static str, load: impl FnOnce()) {
    let id = Id::unique(("friends-loaded", key));
    let now = ui.input(|i| i.time);
    let last = ui.data(|d| d.get_temp::<f64>(id));
    if last.is_none_or(|at| now - at > REFRESH.as_secs_f64()) {
        ui.data_mut(|d| d.insert_temp(id, now));
        load();
    }
    ui.ctx().request_repaint_after(REFRESH);
}

pub fn friends_page(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect_filled(rect, 0.0, c.bg);
    refresh(ui, "friends", || app.client.load_friends());
    controls::header(ui, rect, t::page_title(), None);
    let (list, op) = app
        .client
        .with_state(|s| (s.friends.clone(), s.op("friends").cloned()));
    let mut tab = ui.data(|d| d.get_temp::<Tab>(tab_id())).unwrap_or_default();

    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let width = (body.width() - 48.0).min(MEASURE);
    controls::scroll(ui, body, "friends-page", None, |ui| {
        ui.add_space(20.0);
        let indent = 24.0;
        ui.horizontal(|ui| {
            ui.add_space(indent);
            controls::column(ui, width, |ui| {
                let pending = list.as_ref().map_or(0, |l| l.incoming.len());
                tabs(ui, &mut tab, pending);
                // Before the page: its buttons may open another tab.
                ui.data_mut(|d| d.insert_temp(tab_id(), tab));
                ui.add_space(20.0);
                match tab {
                    Tab::Add => {
                        add_friend(ui, app, width);
                        ui.add_space(28.0);
                        code_card(ui, app, width);
                    }
                    _ => {
                        if tab == Tab::All {
                            super::active_calls::show(ui, app, width);
                        }
                        match (&list, &op) {
                            (Some(list), _) if tab == Tab::All => friend_rows(ui, app, list, width),
                            (Some(list), _) => pending_rows(ui, app, list, width),
                            (None, Some(OpState::Failed(_))) => {
                                if load_error(ui, t::list_load_failed(), false) {
                                    app.client.load_friends();
                                }
                            }
                            (None, _) => {
                                crate::widgets::skeleton::main(
                                    ui,
                                    Rect::from_min_size(ui.cursor().min, vec2(width, 240.0)),
                                    crate::widgets::skeleton::Kind::List,
                                    Id::unique("friends-skeleton"),
                                );
                            }
                        }
                    }
                }
                ui.add_space(24.0);
            });
        });
    });
}

/// "Alle · Ausstehend (n) · Hinzufügen" (`ChipGroup`).
fn tabs(ui: &mut Ui, tab: &mut Tab, pending: usize) {
    let pending_label = if pending > 0 {
        format!("{} ({pending})", t::tab_pending())
    } else {
        t::tab_pending().to_owned()
    };
    controls::row(ui, 8.0, 32.0, |ui| {
        for (value, label) in [
            (Tab::All, t::tab_all()),
            (Tab::Pending, pending_label.as_str()),
            (Tab::Add, t::tab_add()),
        ] {
            let mut button = Button::new(label).small();
            button = if *tab == value {
                button.primary()
            } else {
                button.ghost()
            };
            if ui.add(button).clicked() {
                *tab = value;
            }
        }
    });
}

/// A muted line where a list is empty (`.friends-empty`).
fn empty(ui: &mut Ui, message: &str, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    controls::paragraph(ui, message, text::BODY.line_height(1.6), c.muted, width);
}

/// Who a [`person_row`] shows.
pub(crate) struct RowPerson<'a> {
    pub name: &'a str,
    pub avatar_url: Option<&'a str>,
    /// The line under the name ("@lena · Online").
    pub under: Option<&'a str>,
}

/// The row of a person the friends list carries, under their username.
fn friend_row(
    ui: &mut Ui,
    app: &AppCtx,
    person: &FriendPerson,
    detail: Option<&str>,
    presence: Option<crate::widgets::Presence>,
    buttons: Vec<Button<'_>>,
    width: f32,
) -> Option<usize> {
    let under = match detail {
        Some(detail) => format!("@{} · {detail}", person.username),
        None => format!("@{}", person.username),
    };
    let person = RowPerson {
        name: &person.name,
        avatar_url: person.avatar_url.as_deref(),
        under: Some(&under),
    };
    person_row(ui, app, &person, presence, buttons, width)
}

/// One person's row: avatar, name, the line under it, then the buttons from
/// the right. Returns the index of the button clicked.
pub(crate) fn person_row(
    ui: &mut Ui,
    app: &AppCtx,
    person: &RowPerson<'_>,
    presence: Option<crate::widgets::Presence>,
    buttons: Vec<Button<'_>>,
    width: f32,
) -> Option<usize> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let avatar = Rect::from_min_size(pos2(rect.left(), rect.center().y - 18.0), Vec2::splat(36.0));
    Avatar::new(person.name)
        .image(person.avatar_url, app.images)
        .size(AvatarSize::Md)
        .presence(presence)
        .ring(c.bg)
        .paint(ui, avatar);
    let mut right = rect.right();
    let mut clicked = None;
    for (i, button) in buttons.into_iter().enumerate().rev() {
        let w = button.natural_width(ui);
        let at = Rect::from_min_size(pos2(right - w, rect.center().y - 16.0), vec2(w, 32.0));
        if ui.put(at, button).clicked() {
            clicked = Some(i);
        }
        right = at.left() - 8.0;
    }
    let left = avatar.right() + 12.0;
    let name = line(
        ui,
        person.name,
        text::BODY.weight(600.0),
        c.text,
        right - left,
    );
    match person.under {
        Some(under) => {
            let detail = line(ui, under, text::META, c.muted, right - left);
            paint_mid(ui.painter(), &name, left, rect.center().y - 9.0);
            paint_mid(ui.painter(), &detail, left, rect.center().y + 10.0);
            let at = Rect::from_min_size(pos2(left, rect.center().y + 1.0), detail.size());
            let read = ui.interact(at, ui.scope_id().with(("under", under)), Sense::hover());
            crate::widgets::announce(&read, egui::Role::Label, under);
        }
        None => paint_mid(ui.painter(), &name, left, rect.center().y),
    }
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.bottom() - 0.5);
    clicked
}

fn pending_op(app: &AppCtx, key: &str) -> bool {
    app.client
        .with_state(|s| matches!(s.op(key), Some(OpState::Pending)))
}

fn friend_rows(ui: &mut Ui, app: &mut AppCtx, list: &FriendList, width: f32) {
    if list.friends.is_empty() {
        empty(ui, t::list_empty(), width);
        ui.add_space(12.0);
        if ui.add(Button::new(t::add_open())).clicked() {
            open_add(ui.ctx(), app.nav);
        }
        return;
    }
    let opening = pending_op(app, "dm");
    for friend in &list.friends {
        let user = friend.user.id;
        let status = friend.status.map(|s| match s {
            gelabber_client::PresenceStatus::Idle => t::status_idle().to_owned(),
            _ => t::status_online().to_owned(),
        });
        let place = app
            .client
            .with_state(|s| s.person_call(user))
            .map(|call| overlays::profile::place_text(&call, true));
        let detail: Vec<String> = [status, place].into_iter().flatten().collect();
        let detail = (!detail.is_empty()).then(|| detail.join(" · "));
        let presence = Some(common::presence(
            friend
                .status
                .unwrap_or(gelabber_client::PresenceStatus::Offline),
        ));
        let removing = pending_op(app, &FriendAction::Remove.op(user));
        let buttons = vec![
            Button::new(t::action_message()).small().disabled(opening),
            Button::new(t::action_remove())
                .small()
                .ghost()
                .disabled(removing),
        ];
        match friend_row(
            ui,
            app,
            &friend.user,
            detail.as_deref(),
            presence,
            buttons,
            width,
        ) {
            Some(0) => message(app, user),
            Some(1) => overlays::ask(
                ui.ctx(),
                Question::danger(
                    t::action_remove_confirm(&friend.user.name),
                    Some(t::action_remove_hint()),
                    t::action_remove(),
                    ConfirmAction::RemoveFriend { user },
                ),
            ),
            _ => {}
        }
    }
}

/// "Nachricht": the known DM, else open one and go there.
fn message(app: &mut AppCtx, user: Uuid) {
    let known = app
        .client
        .with_state(|s| s.dms.iter().find(|d| d.peer.id == user).map(|d| d.id));
    match known {
        Some(dm) => app.nav.navigate(&format!("/d/{dm}")),
        None => app.client.start_dm(user),
    }
}

pub(super) fn section_title(ui: &mut Ui, title: &str) {
    let c = Theme::of(ui.ctx()).c;
    let block = Block::single(ui, title, text::META.weight(650.0), c.muted);
    let (rect, response) =
        ui.allocate_exact_size(vec2(block.width(), block.height() + 6.0), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, title);
    block.paint(ui.painter(), rect.min);
}

fn pending_rows(ui: &mut Ui, app: &mut AppCtx, list: &FriendList, width: f32) {
    if list.incoming.is_empty() && list.outgoing.is_empty() {
        empty(ui, t::pending_empty(), width);
        return;
    }
    if !list.incoming.is_empty() {
        section_title(ui, t::pending_incoming());
        for request in &list.incoming {
            let user = request.user.id;
            let buttons = vec![
                Button::new(t::action_accept())
                    .small()
                    .primary()
                    .disabled(pending_op(app, &FriendAction::Accept.op(user))),
                Button::new(t::action_decline())
                    .small()
                    .ghost()
                    .disabled(pending_op(app, &FriendAction::Decline.op(user))),
            ];
            match friend_row(ui, app, &request.user, None, None, buttons, width) {
                Some(0) => app.client.friend_action(FriendAction::Accept, user),
                Some(1) => app.client.friend_action(FriendAction::Decline, user),
                _ => {}
            }
        }
        ui.add_space(20.0);
    }
    if !list.outgoing.is_empty() {
        section_title(ui, t::pending_outgoing());
        for request in &list.outgoing {
            let user = request.user.id;
            let buttons = vec![
                Button::new(t::action_withdraw())
                    .small()
                    .ghost()
                    .disabled(pending_op(app, &FriendAction::Withdraw.op(user))),
            ];
            if friend_row(ui, app, &request.user, None, None, buttons, width).is_some() {
                app.client.friend_action(FriendAction::Withdraw, user);
            }
        }
    }
}

#[derive(Clone, Default)]
struct AddForm {
    typed: String,
    /// The field's error, from the last answer.
    error: Option<String>,
    /// `friend_send` failures seen when the form last sent.
    failures: u64,
    sending: bool,
}

fn add_id() -> Id {
    Id::unique("friends-add-form")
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

/// "Freund hinzufügen" by username or code (`AddFriend`).
fn add_friend(ui: &mut Ui, app: &mut AppCtx, width: f32) {
    let theme = Theme::of(ui.ctx());
    let mut form = ui
        .data(|d| d.get_temp::<AddForm>(add_id()))
        .unwrap_or_default();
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
            Some(OpState::Done) => form.typed.clear(),
            Some(OpState::Failed(error)) if failures != form.failures => {
                form.error = typed_error(error);
            }
            _ => {}
        }
    }
    let block = Block::single(ui, t::add_title(), text::TITLE_SM, theme.c.text);
    let (rect, _) = ui.allocate_exact_size(vec2(width, block.height() + 12.0), Sense::hover());
    block.paint(ui.painter(), rect.min);
    let before = form.typed.clone();
    let out = TextField::new("friend-code", &mut form.typed)
        .label(t::add_label())
        .hint(Some(t::add_hint()))
        .error(form.error.as_deref())
        // i18n-ok: the shape of a username.
        .placeholder("@lena")
        .char_limit(64)
        .show(ui);
    if form.typed != before {
        form.error = None;
    }
    ui.add_space(12.0);
    let blank = form.typed.trim().is_empty();
    let send = ui
        .add(
            Button::new(t::add_submit())
                .primary()
                .disabled(pending || blank),
        )
        .clicked();
    if (send || out.submitted) && !pending && !blank {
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
    ui.data_mut(|d| d.insert_temp(add_id(), form));
}

fn typed_error(error: &gelabber_client::ApiError) -> Option<String> {
    let gelabber_client::ApiError::Api { fields, .. } = error else {
        return None;
    };
    ["username", "code"].iter().find_map(|field| {
        let code = fields.get(field)?.as_str()?;
        Some(crate::rules::field_message(field, code))
    })
}

/// "Dein Freundescode" with copy and a new code (`FriendCodeCard`).
pub fn code_card(ui: &mut Ui, app: &mut AppCtx, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    refresh(ui, "friend_code", || app.client.load_friend_code());
    let (code, regenerating) = app.client.with_state(|s| {
        (
            s.friend_code.clone(),
            matches!(s.op("friend_code_new"), Some(OpState::Pending)),
        )
    });
    let block = Block::single(ui, t::code_title(), text::TITLE_SM, c.text);
    let (rect, _) = ui.allocate_exact_size(vec2(width, block.height() + 6.0), Sense::hover());
    block.paint(ui.painter(), rect.min);
    controls::paragraph(ui, t::code_hint(), controls::HINT, c.muted, width);
    ui.add_space(12.0);
    let shown = code.as_deref().unwrap_or(t::code_loading());
    let style = if code.is_some() {
        text::TITLE.weight(650.0)
    } else {
        text::BODY
    };
    let value = Block::single(
        ui,
        shown,
        style,
        if code.is_some() { c.text } else { c.muted },
    );
    let (at, response) =
        ui.allocate_exact_size(vec2(value.width(), value.height()), Sense::hover());
    value.paint(ui.painter(), at.min);
    crate::widgets::announce(&response, egui::Role::Label, shown);
    ui.add_space(12.0);
    controls::row(ui, 8.0, 32.0, |ui| {
        if ui
            .add(Button::new(t::code_copy()).small().disabled(code.is_none()))
            .clicked()
            && let Some(code) = &code
        {
            if crate::screens::chat::clipboard::copy(ui.ctx(), code) {
                app.toasts.notify(t::code_copied());
            } else {
                app.toasts.error(gelabber_i18n::friends::action_failed());
            }
        }
        if ui
            .add(
                Button::new(t::code_regenerate())
                    .small()
                    .ghost()
                    .disabled(regenerating),
            )
            .clicked()
        {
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

// ------------------------------------------------------------- requests

pub fn requests_page(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect_filled(rect, 0.0, c.bg);
    refresh(ui, "dm_requests", || app.client.load_dm_requests());
    controls::header(ui, rect, t::requests_title(), None);
    let (list, op) = app
        .client
        .with_state(|s| (s.dm_requests.clone(), s.op("dm_requests").cloned()));
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let width = (body.width() - 48.0).min(MEASURE);
    controls::scroll(ui, body, "requests-page", None, |ui| {
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            controls::column(ui, width, |ui| {
                controls::paragraph(ui, t::requests_hint(), controls::HINT, c.muted, width);
                ui.add_space(16.0);
                match (&list, &op) {
                    (Some(list), _) if list.is_empty() => empty(ui, t::requests_empty(), width),
                    (Some(list), _) => {
                        for dm in list {
                            request_row(ui, app, dm, width);
                        }
                    }
                    (None, Some(OpState::Failed(_))) => {
                        if load_error(ui, t::requests_load_failed(), false) {
                            app.client.load_dm_requests();
                        }
                    }
                    (None, _) => crate::widgets::skeleton::main(
                        ui,
                        Rect::from_min_size(ui.cursor().min, vec2(width, 240.0)),
                        crate::widgets::skeleton::Kind::List,
                        Id::unique("requests-skeleton"),
                    ),
                }
                ui.add_space(24.0);
            });
        });
    });
}

fn request_row(ui: &mut Ui, app: &mut AppCtx, dm: &DirectMessage, width: f32) {
    let buttons = vec![
        Button::new(t::requests_open()).small(),
        Button::new(t::action_accept())
            .small()
            .primary()
            .disabled(pending_op(app, &format!("dm_accept:{}", dm.id))),
        Button::new(t::action_decline())
            .small()
            .ghost()
            .disabled(pending_op(app, &format!("dm_decline:{}", dm.id))),
    ];
    let person = RowPerson {
        name: dm.peer.shown_name(),
        avatar_url: dm.peer.avatar_url.as_deref(),
        under: None,
    };
    match person_row(ui, app, &person, None, buttons, width) {
        Some(0) => app.nav.navigate(&format!("/d/{}", dm.id)),
        Some(1) => app.client.accept_dm_request(dm.id),
        Some(2) => app.client.decline_dm_request(dm.id),
        _ => {}
    }
}

/// The bar instead of the composer while the peer's request waits
/// (`RequestBar`): what accepting means, with accept and decline.
pub fn incoming_bar(ui: &mut Ui, app: &mut AppCtx, rect: Rect, dm: &DirectMessage) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect_filled(rect, 0.0, c.bg);
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.top());
    let inner = rect.shrink2(vec2(16.0, 12.0));
    let accept = Button::new(t::action_accept())
        .primary()
        .disabled(pending_op(app, &format!("dm_accept:{}", dm.id)));
    let decline = Button::new(t::action_decline())
        .ghost()
        .disabled(pending_op(app, &format!("dm_decline:{}", dm.id)));
    // Blocking from here too (#565), asked first as in the profile.
    let blocking = app.client.with_state(|s| {
        matches!(
            s.op(&format!("block:{}", dm.peer.id)),
            Some(OpState::Pending)
        )
    });
    let block = Button::new(gelabber_i18n::blocks::action_block())
        .ghost()
        .disabled(blocking);
    let (aw, dw, bw) = (
        accept.natural_width(ui),
        decline.natural_width(ui),
        block.natural_width(ui),
    );
    let buttons_w = aw + 8.0 + dw + 8.0 + bw;
    let note = Block::wrapped(
        ui,
        &t::bar_incoming(dm.peer.shown_name()),
        text::BODY.line_height(1.5),
        c.text,
        (inner.width() - buttons_w - 16.0).max(80.0),
    );
    note.paint(
        ui.painter(),
        pos2(inner.left(), inner.center().y - note.height() / 2.0),
    );
    let a = Rect::from_min_size(
        pos2(inner.right() - buttons_w, inner.center().y - 18.0),
        vec2(aw, 36.0),
    );
    let d = Rect::from_min_size(pos2(a.right() + 8.0, a.top()), vec2(dw, 36.0));
    let b = Rect::from_min_size(pos2(d.right() + 8.0, a.top()), vec2(bw, 36.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    if child.put(a, accept).clicked() {
        app.client.accept_dm_request(dm.id);
    }
    if child.put(d, decline).clicked() {
        app.client.decline_dm_request(dm.id);
        app.nav.navigate("/d/requests");
    }
    if child.put(b, block).clicked() {
        overlays::ask(ui.ctx(), Question::block(dm.peer.id, dm.peer.shown_name()));
    }
}

/// The note above the composer while the user's own request waits.
pub fn outgoing_note(dm: &DirectMessage) -> Option<String> {
    let request = dm.request.filter(|r| !r.incoming)?;
    Some(if request.remaining > 0 {
        t::bar_outgoing(dm.peer.shown_name(), request.remaining)
    } else {
        t::bar_outgoing_full(dm.peer.shown_name())
    })
}

/// The incoming-request bar's height.
pub const BAR_HEIGHT: f32 = 76.0;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;

    use crate::app::testkit::{
        FakeApi, Reply, account, click_role, launcher, lena, wait_for, wait_for_label,
        wait_until_idle,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into};

    /// GEL-261: under "Noch keine Freunde." the button opens "Hinzufügen".
    #[test]
    fn an_empty_friend_list_offers_to_add_a_friend() {
        let _config = TempConfig::new("friends-empty");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                "friends": [], "incoming": [], "outgoing": []
            }))),
            _ => None,
        });
        let mut h = launcher(&api, "/d/friends");
        wait_until_idle(&mut h);
        assert!(h.query_by_label("Anfrage senden").is_none(), "on Alle");
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_label(&mut h, "Anfrage senden");
    }

    type Page = egui_kittest::Harness<'static, crate::Launcher>;

    const FIELD: &str = "Benutzername oder Freundescode";

    /// "Freund hinzufügen" of `user` with `typed` in its field and sent; the
    /// API answers `POST /friends/requests` with `status` and `body`, and
    /// what was sent to it lands in the list.
    fn send(
        config: &str,
        user: serde_json::Value,
        typed: &str,
        status: u16,
        body: serde_json::Value,
    ) -> (TempConfig, Page, Arc<Mutex<Vec<serde_json::Value>>>) {
        let config = TempConfig::new(config);
        let sent: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, request| match (method, path) {
            ("POST", "/friends/requests") => {
                log.lock()
                    .push(serde_json::from_str(request).expect("json"));
                Some(Reply::status(status, body.clone()))
            }
            ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                "friends": [], "incoming": [], "outgoing": []
            }))),
            _ => account(&user, method, path),
        });
        let mut h = launcher(&api, "/d/friends");
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_label(&mut h, "Anfrage senden");
        type_into(&mut h, FIELD, typed);
        h.run_steps(2);
        click_role(&mut h, Role::Button, "Anfrage senden");
        (config, h, sent)
    }

    /// The field's description, as aria-describedby on the web.
    fn wait_for_error(h: &mut Page, text: &str) {
        wait_for(h, "the field's error", |h| {
            input(h, FIELD).accesskit_node().description().as_deref() == Some(text)
        });
    }

    /// GEL-269: a username and a friend code go in the one field.
    #[test]
    fn the_field_sends_a_username_or_a_code() {
        for (n, (user, typed, request)) in [
            (
                lena(),
                " @Jonas.B ",
                serde_json::json!({"username": "jonas.b"}),
            ),
            (
                lena(),
                "K7QX-M2PD",
                serde_json::json!({"code": "K7QX-M2PD"}),
            ),
            (
                lena(),
                "k7qx m2pd",
                serde_json::json!({"code": "k7qx m2pd"}),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let answer = serde_json::json!({"status": "outgoing"});
            let (_config, mut h, sent) =
                send(&format!("friends-sends-{n}"), user, typed, 200, answer);
            wait_for(&mut h, "the request", |_| !sent.lock().is_empty());
            assert_eq!(*sent.lock(), [request], "{typed:?}");
        }
    }

    /// GEL-269: what can be no username is said without asking the server,
    /// whose lookups are limited.
    #[test]
    fn an_invalid_username_is_said_without_a_request() {
        let answer = serde_json::json!({"status": "outgoing"});
        let (_config, mut h, sent) = send("friends-bad-name", lena(), "jo..nas", 200, answer);
        wait_for_error(
            &mut h,
            "Erlaubt sind a–z, 0–9, _ und . (keine zwei Punkte hintereinander).",
        );
        assert!(sent.lock().is_empty());
    }

    /// GEL-269: so is a username nobody has.
    #[test]
    fn an_unknown_username_is_said_at_the_field_alone() {
        let refusal = serde_json::json!({
            "error": "validation_failed",
            "message": "Some fields are invalid.",
            "fields": {"username": "unknown"}
        });
        let (_config, mut h, _) = send("friends-unknown-name", lena(), "jonas", 422, refusal);
        wait_for_error(
            &mut h,
            "Niemand hat diesen Benutzernamen oder Freundescode.",
        );
        wait_until_idle(&mut h);
        assert!(
            h.query_by_label_contains("Die Anfrage wurde nicht gesendet")
                .is_none(),
            "no toast"
        );
    }

    /// GEL-265: an unknown code is said once, at the field: no toast.
    #[test]
    fn an_unknown_code_is_said_at_the_field_alone() {
        let refusal = serde_json::json!({
            "error": "validation_failed",
            "message": "Some fields are invalid.",
            "fields": {"code": "unknown"}
        });
        let (_config, mut h, _) = send("friends-unknown-code", lena(), "ZZZZ-ZZZZ", 422, refusal);
        wait_for_error(
            &mut h,
            "Zu diesem Code gibt es kein Konto. Prüf, ob er stimmt.",
        );
        wait_until_idle(&mut h);
        assert!(
            h.query_by_label_contains("Die Anfrage wurde nicht gesendet")
                .is_none(),
            "no toast"
        );
    }

    /// GEL-265: after a decline the toast says when to ask again.
    #[test]
    fn a_declined_request_says_when_to_ask_again() {
        let refusal = serde_json::json!({
            "error": "friend_request_declined",
            "message": "You can send a new friend request later.",
            "retry_after": 2400
        });
        let (_config, mut h, _) = send("friends-declined", lena(), "K7QX-M2PD", 409, refusal);
        wait_for_label(
            &mut h,
            "Die Anfrage wurde nicht gesendet. Eine neue Freundschaftsanfrage geht in 40 Minuten wieder.",
        );
    }
}
