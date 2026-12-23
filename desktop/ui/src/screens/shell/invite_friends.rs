//! The friends in the invite dialog (GEL-123, web
//! components/InviteFriends.tsx): "Senden" posts the link on screen into
//! the direct message with one of them.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Id, Rect, Role, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{Friend, InviteSend, OpState};
use gelabber_i18n::{chat, friends, servers};
use uuid::Uuid;

use super::common::{line, paint_mid};
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Avatar, AvatarSize, Button, TextField, announce, hairline_h, load_error};

/// More friends than this get a search field.
const SEARCH_ABOVE: usize = 8;
const ROW: f32 = 48.0;
/// About five rows; the rest scrolls inside the dialog.
const LIST_MAX: f32 = 250.0;

/// The list's state while the dialog is open.
#[derive(Default)]
pub struct InviteFriends {
    asked: bool,
    query: String,
    sends: HashMap<Uuid, Delivery>,
    /// Gone with the dialog: a send that fails afterwards is a toast.
    open: Arc<()>,
}

/// The link's way to one friend.
struct Delivery {
    to: InviteSend,
    link: String,
    /// What the row says of a failed one, from when it failed.
    failure: Option<String>,
    /// "Senden", when it had the focus as it was pressed.
    focus: Option<Id>,
}

/// What stands at a row's end.
enum End<'a> {
    Member,
    Sent,
    Sending,
    /// "Senden" with the link it sends; `None` while one is being made.
    Send(Option<&'a str>),
}

impl InviteFriends {
    /// Draws the friends of the account for an invite to `server`; `link`
    /// is the one on screen, `None` while another is being made. True when
    /// it went out to someone.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        server: Uuid,
        link: Option<&str>,
    ) -> bool {
        if !self.asked {
            self.asked = true;
            app.client.load_friends();
            if app.client.with_state(|s| s.raw_detail(server).is_none()) {
                app.client.refresh_server(server);
            }
        }
        let failed = |op: &str| {
            app.client
                .with_state(|s| matches!(s.op(op), Some(OpState::Failed(_))))
        };
        let Some(list) = app.client.with_state(|s| s.friends.clone()) else {
            if failed("friends") && load_error(ui, friends::list_load_failed(), false) {
                app.client.load_friends();
            }
            return false;
        };
        let listed: Vec<Friend> = list
            .friends
            .into_iter()
            .filter(|friend| !friend.deactivated)
            .collect();
        let members: Option<Vec<Uuid>> = app.client.with_state(|s| {
            s.raw_detail(server)
                .map(|d| d.members.iter().map(|m| m.user_id).collect())
        });
        // Nobody is offered an invite to a server they may be in already.
        if listed.is_empty() || members.is_none() && !failed(&format!("server:{server}")) {
            return false;
        }
        let members = members.unwrap_or_default();

        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let width = ui.available_width();
        let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
        hairline_h(ui.painter(), &theme, rule.x_range(), rule.top());
        text::label(
            ui,
            &servers::invite_friends().to_uppercase(),
            text::CAPS,
            c.muted,
        );
        let searchable = listed.len() > SEARCH_ABOVE;
        if searchable {
            TextField::new("invite-friends-search", &mut self.query)
                .name(friends::search_label())
                .placeholder(friends::search_label())
                .char_limit(64)
                .show(ui);
        }
        let rows: Vec<&Friend> = listed
            .iter()
            .filter(|friend| !searchable || super::friends::matches(friend, &self.query))
            .collect();
        if rows.is_empty() {
            let none = friends::search_empty(self.query.trim());
            let read = text::label(ui, &none, text::META, c.muted);
            announce(&read, Role::Status, &none);
            return false;
        }
        let mut went_out = false;
        egui::ScrollArea::vertical()
            .id_salt("invite-friends")
            .max_height(LIST_MAX)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for friend in rows {
                    let member = members.contains(&friend.user.id);
                    went_out |= self.row(ui, app, friend, member, link);
                }
            });
        went_out
    }

    /// One friend; true when "Senden" was pressed.
    fn row(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        friend: &Friend,
        member: bool,
        link: Option<&str>,
    ) -> bool {
        let user = &friend.user;
        let delivery = self.sends.get_mut(&user.id);
        let op = delivery
            .as_ref()
            .and_then(|d| app.client.with_state(|s| s.op(&d.to.op()).cloned()));
        let end = match &op {
            _ if member => End::Member,
            Some(OpState::Done) => End::Sent,
            Some(OpState::Pending) => End::Sending,
            _ => End::Send(link),
        };
        let mut focus = None;
        let mut failure = None;
        if let Some(delivery) = delivery {
            if let (End::Send(_), Some(OpState::Failed(error))) = (&end, &op) {
                failure = Some(&*delivery.failure.get_or_insert_with(|| {
                    failure_message(&Failure::from_api(error), chrono::Utc::now())
                }));
            }
            if matches!(end, End::Sent) {
                focus = delivery.focus.take();
            }
        }

        let c = Theme::of(ui.ctx()).c;
        let width = ui.available_width();
        let send_to = servers::invite_send_to(&user.name);
        let button = Button::new(servers::invite_send())
            .name(&send_to)
            .small()
            .disabled(matches!(end, End::Send(None)))
            .pending(matches!(end, End::Sending).then_some(chat::row_sending()));
        let said = match end {
            End::Member => Some(servers::invite_member()),
            End::Sent => Some(servers::invite_sent()),
            End::Sending | End::Send(_) => None,
        }
        .map(|said| (said, Block::single(ui, said, text::UI, c.muted)));
        let end_width = match &said {
            Some((_, block)) => block.width(),
            None => button.natural_width(ui),
        };
        let left = 32.0 + 12.0;
        let room = width - left - 12.0 - end_width;
        let detail = match failure {
            Some(reason) => Block::wrapped(ui, reason, text::META, c.danger, room),
            None => line(
                ui,
                &format!("@{}", user.username),
                text::META,
                c.muted,
                room,
            ),
        };
        let styled = gelabber_client::NameStyle::personal(&user.style);
        let name = crate::name::Name::new(ui, &styled, text::UI.weight(600.0))
            .line(ui, &user.name, c.text, room);
        let lines = name.height() + detail.height();
        let height = ROW.max(lines + 8.0);
        let (rect, row) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        announce(&row, Role::Label, &user.name);
        let avatar =
            Rect::from_min_size(pos2(rect.left(), rect.center().y - 16.0), Vec2::splat(32.0));
        Avatar::new(Some(user.id), &user.name)
            .image(user.avatar_url.as_deref(), app.images)
            .size(AvatarSize::Sm)
            .paint(ui, avatar);
        let top = rect.center().y - lines / 2.0;
        name.paint(ui.painter(), pos2(rect.left() + left, top));
        let under = pos2(rect.left() + left, top + name.height());
        detail.paint(ui.painter(), under);
        if let Some(reason) = failure {
            let at = Rect::from_min_size(under, detail.size());
            let read = ui.interact(at, Id::unique(("invite-failed", user.id)), Sense::hover());
            announce(&read, Role::Alert, reason);
        }

        if let Some((said, block)) = said {
            let at = Rect::from_center_size(
                pos2(rect.right() - end_width / 2.0, rect.center().y),
                block.size(),
            );
            let id = Id::unique(("invite-said", user.id));
            let read = ui.interact(at, id, Sense::focusable_noninteractive());
            announce(&read, Role::Status, said);
            paint_mid(ui.painter(), &block, at.left(), at.center().y);
            // In place of the pressed button, with its focus.
            if focus.is_some_and(|button| {
                ui.memory(|m| m.focused().is_none_or(|focused| focused == button))
            }) {
                read.request_focus();
            }
            return false;
        }
        let at = Rect::from_min_size(
            pos2(rect.right() - end_width, rect.center().y - 16.0),
            vec2(end_width, 32.0),
        );
        // Placed aside: the next row starts under this one, not the button.
        let pressed = controls::place(ui, UiBuilder::new().max_rect(at), |ui| ui.add(button));
        let (End::Send(Some(link)), true) = (end, pressed.clicked()) else {
            return false;
        };
        let to = match self.sends.remove(&user.id) {
            // A new link is a new message.
            Some(before) if before.link == link => before.to,
            _ => InviteSend::new(user.id),
        };
        app.client
            .send_invite(to, &user.name, link, Arc::downgrade(&self.open));
        let delivery = Delivery {
            to,
            link: link.to_owned(),
            failure: None,
            focus: pressed.has_focus().then_some(pressed.id),
        };
        self.sends.insert(user.id, delivery);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use super::*;
    use crate::Launcher;
    use crate::app::testkit::{
        FakeApi, HOME, Reply, click, launcher, wait_for, wait_for_label, wait_until,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
    const MIA: &str = "00000000-0000-4000-8000-00000000007d";
    const ADA: &str = "00000000-0000-4000-8000-00000000007f";
    const DM: &str = "00000000-0000-4000-8000-0000000000d7";

    fn friend(id: &str, name: &str) -> Value {
        json!({
            "user": {"id": id, "name": name, "username": name.to_lowercase(),
                     "avatar_url": null},
            "since": "2026-12-01T12:00:00Z",
        })
    }

    /// Lena's `friends`, Mia a member of the server beside her, and an own
    /// link to it; `message` answers the posts, whose bodies are kept.
    fn api(
        friends: Vec<Value>,
        message: impl Fn(&Value) -> Reply + Send + Sync + 'static,
    ) -> (FakeApi, Arc<Mutex<Vec<Value>>>) {
        let posted = Arc::new(Mutex::new(Vec::new()));
        let log = posted.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let body = || serde_json::from_str::<Value>(body).expect("body");
            match (method, path) {
                ("GET", "/friends") => Some(Reply::json(
                    json!({"friends": friends, "incoming": [], "outgoing": []}),
                )),
                ("POST", "/dms") => {
                    assert_eq!(body(), json!({"user_id": JONAS}));
                    Some(Reply::json(json!({
                        "id": DM, "kind": "dm", "callable": false, "created_at": "2026-12-01T12:00:00Z",
                        "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                    })))
                }
                ("POST", at) if at == format!("/channels/{DM}/messages") => {
                    let body = body();
                    log.lock().push(body.clone());
                    Some(message(&body))
                }
                ("POST", at) if at == format!("/servers/{HOME}/invites") => {
                    Some(Reply::json(json!({
                        "code": "neuerlink222", "server_id": HOME, "created_by": HOME,
                        "created_at": "2026-12-01T12:00:00Z", "expires_at": null,
                        "max_uses": null, "uses": 0,
                        "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
                    })))
                }
                ("GET", at) if at == format!("/servers/{HOME}") => {
                    let mut reply = workspace(method, path)?;
                    let mut mia = reply.body["members"][0].clone();
                    mia["user_id"] = MIA.into();
                    mia["name"] = "Mia".into();
                    mia["role"] = "member".into();
                    reply.body["members"].as_array_mut()?.push(mia);
                    Some(reply)
                }
                _ => workspace(method, path),
            }
        });
        (api, posted)
    }

    fn accepted(body: &Value) -> Reply {
        Reply::status(
            201,
            json!({
                "id": Uuid::new_v4(), "channel_id": DM,
                "author": {"id": crate::app::testkit::LENA, "name": "Lena"},
                "content": body["content"], "created_at": "2026-12-20T12:00:00Z",
                "revision": 1, "created_order": 1, "nonce": body["nonce"],
            }),
        )
    }

    fn open_dialog(api: &FakeApi) -> Harness<'static, Launcher> {
        let mut harness = launcher(api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        let home = HOME.parse().expect("id");
        super::super::dialogs::open_invite(&harness.ctx.clone(), home, "Wohnzimmer");
        harness
    }

    fn revoked(api: &FakeApi) -> bool {
        let seen = api.seen.lock();
        seen.iter().any(|r| r.starts_with("DELETE /invites/"))
    }

    #[test]
    fn sends_the_link_shown_into_the_dm_and_keeps_it() {
        let _config = TempConfig::new("invite-friends-send");
        let (api, posted) = api(vec![friend(JONAS, "Jonas")], accepted);
        let mut harness = open_dialog(&api);
        click(&mut harness, "Senden an Jonas");
        wait_for_label(&mut harness, "Gesendet");
        assert!(harness.query_by_label("Senden an Jonas").is_none());
        let posted = posted.lock().clone();
        assert_eq!(posted.len(), 1);
        let link = format!("{}/invite/neuerlink222", api.origin);
        assert_eq!(posted[0]["content"], link);
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);
        assert!(!crate::screens::shell::dialog_open(&harness.ctx));
        assert!(!revoked(&api), "the link sent still works");
    }

    #[test]
    fn a_member_has_no_button_and_a_deactivated_friend_no_row() {
        let _config = TempConfig::new("invite-friends-member");
        let mut tom = friend("00000000-0000-4000-8000-00000000007e", "Tom");
        tom["deactivated"] = true.into();
        let friends = vec![friend(JONAS, "Jonas"), friend(MIA, "Mia"), tom];
        let (api, _) = api(friends, accepted);
        let mut harness = open_dialog(&api);
        wait_for_label(&mut harness, "Senden an Jonas");
        assert!(harness.query_by_label("Mitglied").is_some());
        assert!(harness.query_by_label("Senden an Mia").is_none());
        assert!(harness.query_by_label("Tom").is_none());
    }

    #[test]
    fn a_failed_send_says_why_and_goes_again_as_the_same_message() {
        let _config = TempConfig::new("invite-friends-retry");
        let refused = AtomicBool::new(false);
        let friends = vec![friend(JONAS, "Jonas"), friend(ADA, "Ada")];
        let (api, posted) = api(friends, move |body| {
            if refused.swap(true, Ordering::SeqCst) {
                accepted(body)
            } else {
                Reply::error(403, "dm_not_allowed")
            }
        });
        let mut harness = open_dialog(&api);
        click(&mut harness, "Senden an Jonas");
        let reason = gelabber_i18n::auth::error_dm_not_allowed();
        wait_for_label(&mut harness, reason);
        // The row grows with its reason: the next one starts below it.
        let below = harness.get_by_label("Ada").rect();
        assert!(harness.get_by_label(reason).rect().bottom() <= below.top());
        click(&mut harness, "Senden an Jonas");
        wait_for_label(&mut harness, "Gesendet");
        assert!(harness.query_by_label(reason).is_none());
        let posted = posted.lock();
        assert_eq!(posted.len(), 2);
        assert!(posted[0]["nonce"].is_string());
        assert_eq!(posted[0]["nonce"], posted[1]["nonce"]);
    }

    #[test]
    fn a_send_that_fails_after_the_dialog_closed_is_a_toast() {
        let _config = TempConfig::new("invite-friends-closed");
        let release = Arc::new(AtomicBool::new(false));
        let hold = release.clone();
        let (api, posted) = api(vec![friend(JONAS, "Jonas")], move |_| {
            while !hold.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Reply::error(403, "dm_not_allowed")
        });
        let mut harness = open_dialog(&api);
        click(&mut harness, "Senden an Jonas");
        wait_for(&mut harness, "the held message", |_| {
            !posted.lock().is_empty()
        });
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the closed dialog", |h| {
            !crate::screens::shell::dialog_open(&h.ctx)
        });
        release.store(true, Ordering::SeqCst);
        let reason = gelabber_i18n::auth::error_dm_not_allowed();
        wait_until(&mut harness, "the toast", |h| {
            let app = h.state_mut().app().expect("app");
            app.toast_texts() == [servers::invite_not_sent_to("Jonas", reason)]
        });
    }

    #[test]
    fn nine_friends_get_a_search() {
        let _config = TempConfig::new("invite-friends-search");
        let names = [
            "Ada", "Ben", "Cem", "Dana", "Emil", "Finn", "Gina", "Hugo", "Ida",
        ];
        let friends = |count: usize| {
            let one = |(n, name): (usize, &&str)| {
                friend(&Uuid::from_u128(0x500 + n as u128).to_string(), name)
            };
            names[..count].iter().enumerate().map(one).collect()
        };
        let (eight, _) = api(friends(8), accepted);
        let mut harness = open_dialog(&eight);
        wait_for_label(&mut harness, "Senden an Ada");
        assert!(harness.query_by_label("Freunde suchen").is_none());

        let (nine, _) = api(friends(9), accepted);
        let mut harness = open_dialog(&nine);
        wait_for_label(&mut harness, "Freunde suchen");
        let field = harness.get_by_label("Freunde suchen");
        assert!(!field.accesskit_node().is_disabled());
        field.focus();
        harness.step();
        harness.get_by_label("Freunde suchen").type_text("ida");
        wait_for(&mut harness, "only Ida", |h| {
            h.query_by_label("Senden an Ida").is_some()
                && h.query_by_label("Senden an Ada").is_none()
        });
    }
}
