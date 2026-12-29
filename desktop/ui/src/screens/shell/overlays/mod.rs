//! The workspace's overlays beside the server dialogs: the quick switcher
//! (Strg+K) and the shortcut sheet (Strg+/), the profile dialogs with
//! moderation, the notification settings, the report dialog (GEL-131),
//! the confirm host and the new-message toasts (web QuickSwitcher.tsx,
//! MemberProfileDialog.tsx, UserProfileDialog.tsx, MemberActions.tsx,
//! NotificationSettingsDialog.tsx, ConfirmHost.tsx, MessageToasts.tsx)
//! and the inbox (Strg+I, GEL-221). One overlay is open at a time; a
//! question of the confirm host stacks on top of it.

pub mod confirm;
pub mod inbox;
pub mod message_toasts;
pub mod nickname;
pub mod notify;
pub mod picker;
pub mod profile;
pub mod reminder;
pub mod report;
pub mod saved;
pub mod scheduled;
mod shared;
pub mod shortcut_sheet;
pub mod switcher;

use std::sync::Arc;

use egui::{Key, Modifiers, Ui};
use gelabber_client::store::SavedView;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::chat::attachments::Lightbox;
use crate::screens::chat::{self, ChatRequest};
use crate::screens::settings::profile::animated_avatar_url;

pub use confirm::{ConfirmAction, Question, open_link};
pub use inbox::InboxView;
pub use notify::Target;

pub enum Overlay {
    Switcher(switcher::Switcher),
    Shortcuts,
    Member(profile::MemberDialog),
    User(profile::UserDialog),
    Notify(notify::NotifyDialog),
    Report(report::ReportDialog),
    Nickname(nickname::NicknameDialog),
    Inbox(inbox::Inbox),
    Scheduled(scheduled::ScheduledDialog),
    Saved(saved::SavedDialog),
    Reminder(reminder::ReminderDialog),
    /// The listing behind a server tag (GEL-98).
    Listing(Uuid),
}

#[derive(Default)]
struct OverlayState {
    /// The account the open overlays and held toasts belong to.
    account: Option<Uuid>,
    overlay: Option<Overlay>,
    question: Option<Question>,
    /// A profile's picture shown large over everything (GEL-332).
    avatar: Option<Lightbox>,
    toasts: message_toasts::MessageToasts,
    /// The route the open dialogs belong to.
    route: Option<Route>,
    /// The frame the last overlay or dialog opened in.
    opened: u64,
}

/// Notes that a dialog or overlay opens now: one opened in the frame a
/// route changed belongs to the new route (an invite prompt).
pub(super) fn opened(ctx: &egui::Context) {
    shared(ctx).lock().opened = ctx.cumulative_frame_nr();
}

/// After a route change (back, a link) a dialog closes when the part of
/// the page that owns it on the web goes: the member panel's profile off
/// the server, the sidebar's channel and invite dialogs with their server,
/// the DM page's profile and "Neue Nachricht" outside the DMs. The global
/// hosts (switcher, notifications, confirm) stay, as on the web.
pub(super) fn follow_route(ctx: &egui::Context, client: &gelabber_client::Client, route: &Route) {
    let state = shared(ctx);
    let mut s = state.lock();
    if s.route.as_ref() == Some(route) {
        return;
    }
    let first = s.route.is_none();
    s.route = Some(route.clone());
    if first || s.opened == ctx.cumulative_frame_nr() {
        return;
    }
    let server = match route {
        Route::Server(s) | Route::Channel(s, _) | Route::Whiteboard(s) => Some(*s),
        _ => None,
    };
    let dms = matches!(
        route,
        Route::Dms | Route::Friends | Route::OperatorMessages | Route::Dm(_)
    );
    s.overlay = match s.overlay.take() {
        Some(Overlay::Member(m)) if Some(m.server()) != server => None,
        Some(Overlay::User(_)) if !matches!(route, Route::Dm(_)) => None,
        other => other,
    };
    drop(s);
    super::state::with(ctx, |s| {
        let keep = match &s.dialog {
            Some(super::state::Dialog::Channel(form)) => server == Some(form.server),
            Some(super::state::Dialog::Category(form)) => server == Some(form.server),
            Some(super::state::Dialog::Invite(invite)) => server == Some(invite.server),
            Some(super::state::Dialog::CallStatus(edit)) => server == Some(edit.server),
            Some(super::state::Dialog::ServerProfile(edit)) => server == Some(edit.server),
            Some(super::state::Dialog::RoleChoice(edit)) => server == Some(edit.server),
            Some(super::state::Dialog::Event(event)) => server == Some(event.server),
            Some(super::state::Dialog::Rules(reading)) => server == Some(reading.server),
            Some(super::state::Dialog::NewPost(draft)) => server == Some(draft.server),
            Some(super::state::Dialog::PostEdit(edit)) => server == Some(edit.server),
            Some(super::state::Dialog::NewMessage(_)) => dms,
            // A group's dialog stays on its page (GEL-311).
            Some(super::state::Dialog::Group(group)) => *route == Route::Dm(group.group),
            Some(
                super::state::Dialog::Add
                | super::state::Dialog::Create(_)
                | super::state::Dialog::Join(_)
                | super::state::Dialog::RailFolder(_)
                | super::state::Dialog::AddFriend(_)
                | super::state::Dialog::SentRequests,
            )
            | None => true,
        };
        if !keep {
            if let Some(super::state::Dialog::Invite(invite)) = &s.dialog {
                super::dialogs::close_invite(client, invite);
            }
            s.dialog = None;
        }
    });
}

/// Another account signed in: nothing of the one before stays open or
/// held (a question, a profile, the switcher, its toasts).
pub(super) fn switch_account(ctx: &egui::Context, user: Uuid) {
    let state = shared(ctx);
    let mut s = state.lock();
    if s.account != Some(user) {
        *s = OverlayState {
            account: Some(user),
            ..OverlayState::default()
        };
    }
}

fn shared(ctx: &egui::Context) -> Arc<Mutex<OverlayState>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::unique("gelabber-overlays"), || {
            Arc::new(Mutex::new(OverlayState::default()))
        })
        .clone()
    })
}

/// A left-to-right row of lines exactly `height` tall (`ui.horizontal`
/// would be at least the 36px interact size). What does not fit wraps
/// onto a new line `gap` below, as `flex-wrap: wrap; gap` does on the web,
/// instead of painting past the dialog.
pub fn row<R>(ui: &mut Ui, height: f32, gap: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), height),
        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
        |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
            add(ui)
        },
    )
    .inner
}

/// Opens `overlay` in place of the one open now.
pub fn open(ctx: &egui::Context, overlay: Overlay) {
    let state = shared(ctx);
    let mut s = state.lock();
    s.overlay = Some(overlay);
    s.opened = ctx.cumulative_frame_nr();
    ctx.request_repaint();
}

/// The quick switcher, from a control that stands for Strg+K ("Springen
/// zu …" in the sidebars' headers and the overview).
pub fn open_switcher(ctx: &egui::Context) {
    crate::widgets::set_keyboard_focus(ctx, false);
    open(ctx, Overlay::Switcher(switcher::Switcher::default()));
}

/// The shortcut sheet, from the account menu's "Tastenkürzel" (GEL-206).
pub fn open_shortcuts(ctx: &egui::Context) {
    open(ctx, Overlay::Shortcuts);
}

/// The inbox on `view` (GEL-221): the rail's button, Strg+I and the
/// overview's "x weitere Kanäle".
pub fn open_inbox(ctx: &egui::Context, view: InboxView) {
    open(ctx, Overlay::Inbox(inbox::Inbox::new(view)));
}

/// The scheduled messages (GEL-96): the line over the composer and the
/// account menu.
pub fn open_scheduled(ctx: &egui::Context) {
    open(
        ctx,
        Overlay::Scheduled(scheduled::ScheduledDialog::default()),
    );
}

/// The messages saved for later (GEL-120): the user panel's button.
pub fn open_saved(ctx: &egui::Context, client: &gelabber_client::Client) {
    client.open_saved();
    open(ctx, Overlay::Saved(saved::SavedDialog::default()));
}

/// When to remind of `message`, from its menu.
pub fn open_reminder(ctx: &egui::Context, client: &gelabber_client::Client, message: Uuid) {
    let dialog = reminder::ReminderDialog::new(client, message);
    open(ctx, Overlay::Reminder(dialog));
}

/// `MemberProfileDialog` for `member` of `server`.
pub fn open_member(ctx: &egui::Context, server: Uuid, member: Uuid) {
    open(
        ctx,
        Overlay::Member(profile::MemberDialog::new(server, member)),
    );
}

/// `UserProfileDialog` for a DM peer.
pub fn open_user(ctx: &egui::Context, user: Uuid) {
    open(ctx, Overlay::User(profile::UserDialog::new(user)));
}

/// `openListingCard`: `server`'s listing, in place of the overlay whose
/// server tag was clicked (a profile).
pub fn open_listing(ctx: &egui::Context, server: Uuid) {
    crate::screens::discover::load_card(ctx, server);
    open(ctx, Overlay::Listing(server));
}

/// `openNotificationSettings`.
pub fn open_notifications(ctx: &egui::Context, target: Target) {
    open(
        ctx,
        Overlay::Notify(notify::NotifyDialog::new(target, None)),
    );
}

/// The same as a menu at the bell drawn in `bell`; a second press on the
/// bell closes it.
fn toggle_bell(ctx: &egui::Context, target: Target, bell: egui::Rect) {
    let shared = shared(ctx);
    let mut s = shared.lock();
    if matches!(&s.overlay, Some(Overlay::Notify(n)) if n.bell.is_some() && n.target == target) {
        s.overlay = None;
        return;
    }
    drop(s);
    let menu = notify::NotifyDialog::new(target, Some(bell));
    open(ctx, Overlay::Notify(menu));
}

/// The report dialog for `target`, in place of the overlay it opens from
/// (a profile).
pub fn open_report(ctx: &egui::Context, target: report::Target) {
    open(ctx, Overlay::Report(report::ReportDialog::new(target)));
}

/// "Spitzname festlegen" for `user`, whose account is called `name`
/// (GEL-313), in place of the overlay it opens from (a profile).
pub fn open_nickname(ctx: &egui::Context, app: &AppCtx, user: Uuid, name: &str) {
    let current = app
        .client
        .with_state(|s| s.nickname(user).map(str::to_owned));
    let dialog = nickname::NicknameDialog::new(user, name, current.as_deref());
    open(ctx, Overlay::Nickname(dialog));
}

/// `confirmAction`: a new question replaces an open one.
pub fn ask(ctx: &egui::Context, question: Question) {
    let state = shared(ctx);
    let mut s = state.lock();
    s.question = Some(question);
    s.opened = ctx.cumulative_frame_nr();
    ctx.request_repaint();
}

/// Shows the uploaded avatar at `url` large, as the chat's image viewer
/// does, over the profile it was clicked in (GEL-332); an animated one
/// plays there (GEL-330).
pub fn open_avatar(ctx: &egui::Context, url: &str, name: &str) {
    let name = name.to_owned();
    shared(ctx).lock().avatar = Some(match animated_avatar_url(url) {
        Some(animation) => Lightbox::animated_avatar(animation, name),
        None => Lightbox::single(url.to_owned(), name),
    });
    ctx.request_repaint();
}

/// Whether an overlay or a question is open (the shell pauses its
/// shortcuts meanwhile).
pub fn is_open(ctx: &egui::Context) -> bool {
    let s = shared(ctx);
    let s = s.lock();
    s.overlay.is_some() || s.question.is_some()
}

/// What a key press opens ([`keys`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opens {
    Switcher,
    Inbox,
    Shortcuts,
}

/// `italic`: Strg/⌘+I is a message field's right now.
fn opens(key: Key, modifiers: Modifiers, italic: bool) -> Option<Opens> {
    if !modifiers.command || modifiers.alt {
        return None;
    }
    match key {
        Key::K if !modifiers.shift => Some(Opens::Switcher),
        Key::I if !modifiers.shift && !italic => Some(Opens::Inbox),
        // "/" needs Umschalt on German keyboards.
        Key::Slash => Some(Opens::Shortcuts),
        _ => None,
    }
}

/// Strg/⌘+K, Strg/⌘+/ (`shellShortcut`) and Strg/⌘+I, which opens and
/// closes the inbox (GEL-221): taken before the pages see them, so a
/// focused composer does not swallow them. Strg/⌘+I over selected text in
/// a message field is that field's (GEL-333).
pub fn keys(ui: &Ui, other_dialog: bool) {
    let ctx = ui.ctx();
    let mut pressed = Vec::new();
    let italic = chat::format_bar::takes_italic(ctx);
    ctx.input_mut(|i| {
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } = event
            else {
                return true;
            };
            let opens = opens(*key, *modifiers, italic);
            pressed.extend(opens);
            opens.is_none()
        });
    });
    let Some(what) = pressed.pop().filter(|_| !other_dialog) else {
        return;
    };
    let state = shared(ctx);
    let mut s = state.lock();
    if s.question.is_some() {
        return;
    }
    // A keyboard opening shows the focus ring, as :focus-visible does.
    crate::widgets::set_keyboard_focus(ctx, true);
    s.opened = ctx.cumulative_frame_nr();
    s.overlay = match what {
        Opens::Inbox if matches!(s.overlay, Some(Overlay::Inbox(_))) => None,
        Opens::Inbox => Some(Overlay::Inbox(inbox::Inbox::new(InboxView::Mentions))),
        Opens::Switcher => Some(Overlay::Switcher(switcher::Switcher::default())),
        Opens::Shortcuts => Some(Overlay::Shortcuts),
    };
}

/// Draws the open overlay, the question over it and the new-message
/// toasts; takes the chat's requests and the client's notices first.
pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    let ctx = ui.ctx().clone();
    follow_route(&ctx, app.client, app.nav.route());
    for request in chat::take_requests(&ctx) {
        match request {
            ChatRequest::Notifications {
                channel,
                server,
                name,
                bell,
            } => toggle_bell(
                &ctx,
                match server {
                    Some(server) => Target {
                        forum: app.client.with_state(|s| s.forum(channel).is_some()),
                        ..Target::channel(channel, server, name)
                    },
                    None => Target::dm(channel, name),
                },
                bell,
            ),
            ChatRequest::Profile { user } => open_user(&ctx, user),
            ChatRequest::Member { server, user } => open_member(&ctx, server, user),
            ChatRequest::Report {
                message,
                author,
                name,
            } => open_report(
                &ctx,
                report::Target::Message {
                    id: message,
                    author,
                    name,
                },
            ),
            ChatRequest::Flag {
                message,
                name,
                excerpt,
            } => open_report(
                &ctx,
                report::Target::Flag {
                    id: message,
                    name,
                    excerpt,
                },
            ),
        }
    }
    let state = shared(&ctx);
    message_toasts::collect(&ctx, app, &mut state.lock().toasts);

    let (mut overlay, mut question, mut avatar) = {
        let mut s = state.lock();
        (s.overlay.take(), s.question.take(), s.avatar.take())
    };
    // The picture over a profile takes Esc; the dialog under it stays.
    let avatar_escape =
        avatar.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    // The question on top gets Esc and Enter; the overlay under it none.
    let escape =
        question.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let keep = match &mut overlay {
        Some(Overlay::Switcher(s)) => switcher::show(ui, app, s),
        Some(Overlay::Shortcuts) => shortcut_sheet::show(ui),
        Some(Overlay::Member(m)) => profile::member_dialog(ui, app, m),
        Some(Overlay::User(u)) => profile::user_dialog(ui, app, u),
        Some(Overlay::Notify(n)) => notify::show(ui, app, n),
        Some(Overlay::Report(r)) => report::show(ui, app, r),
        Some(Overlay::Nickname(d)) => nickname::show(ui, app, d),
        Some(Overlay::Inbox(b)) => inbox::show(ui, app, b),
        Some(Overlay::Scheduled(d)) => scheduled::show(ui, app, d),
        Some(Overlay::Saved(d)) => saved::show(ui, app, d),
        Some(Overlay::Reminder(d)) => reminder::show(&ctx, app, d),
        Some(Overlay::Listing(server)) => crate::screens::discover::card(&ctx, app, *server),
        None => false,
    };
    let answered = match &mut question {
        Some(q) => confirm::show(ui, app, q, escape),
        None => false,
    };
    if avatar_escape {
        avatar = None;
    } else {
        chat::attachments::show_lightbox(&ctx, app, &mut avatar);
    }
    let mut s = state.lock();
    if s.avatar.is_none() {
        s.avatar = avatar;
    }
    if keep && s.overlay.is_none() {
        s.overlay = overlay;
    }
    if !answered && s.question.is_none() {
        s.question = question;
    }
    let saved_open = matches!(s.overlay, Some(Overlay::Saved(_)));
    if !saved_open && app.client.with_state(|s| s.saved != SavedView::Closed) {
        app.client.close_saved();
    }
    let mut toasts = std::mem::take(&mut s.toasts);
    drop(s);
    message_toasts::show(ui, app, &mut toasts);
    state.lock().toasts = toasts;
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use egui::{Rect, Sense, UiBuilder, vec2};

    /// `flex-wrap: wrap; gap: 12px` (`.member-profile__actions`): what
    /// does not fit wraps onto a new row 12 below, each keeps its height,
    /// and what follows the row starts under its last line.
    #[test]
    fn a_row_wraps_what_does_not_fit() {
        type Laid = (Rect, Vec<Rect>, Rect);
        let laid: Rc<RefCell<Option<Laid>>> = Rc::default();
        let out = laid.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(400.0, 400.0))
            .build_ui(move |ui| {
                let bounds = Rect::from_min_size(ui.max_rect().min, vec2(300.0, 300.0));
                ui.scope_builder(UiBuilder::new().max_rect(bounds), |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let mut items = Vec::new();
                    // Four 120 wide buttons: two fit in 300 with the gap.
                    super::row(ui, 40.0, 12.0, |ui| {
                        for _ in 0..4 {
                            items.push(ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click()).0);
                        }
                    });
                    let below = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover()).0;
                    *out.borrow_mut() = Some((bounds, items, below));
                });
            });
        harness.run();
        let (bounds, items, below) = laid.borrow().clone().expect("drawn");
        for item in &items {
            assert!(item.right() <= bounds.right(), "{item:?} past {bounds:?}");
            assert_eq!(item.height(), 40.0);
        }
        assert_eq!(items[0].top(), items[1].top());
        assert_eq!(items[1].left(), items[0].right() + 12.0);
        assert_eq!(items[2].left(), bounds.left());
        assert_eq!(items[2].top(), items[1].bottom() + 12.0);
        assert_eq!(items[3].top(), items[2].top());
        assert!(below.top() >= items[3].bottom(), "{below:?}");
    }
}
