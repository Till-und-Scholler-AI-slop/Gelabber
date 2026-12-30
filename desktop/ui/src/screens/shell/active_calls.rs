//! The running calls of all the user's servers on the friends page
//! (GEL-241), each with the way in. Rows keep their places while the pointer
//! or the focus is on the list.

use egui::{Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::store::{ActiveRow, fresh_rows, held_rows};
use gelabber_i18n::{friends as t, servers};
use uuid::Uuid;

use super::common::{self, line, paint_mid};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::voice::entry::{self, Entry};
use crate::screens::voice::session;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::Button;

const ROW: f32 = 56.0;
/// Rows shown before "Alle anzeigen" (`ACTIVE_CALLS_MAX`).
const SHOWN: usize = 5;
/// Avatars in one row (`ACTIVE_AVATARS_MAX`).
const AVATARS: usize = 5;
const AVATAR: f32 = 24.0;
const AVATAR_GAP: f32 = 4.0;
/// What the names keep before the avatars give way.
const TEXT_MIN: f32 = 140.0;

#[derive(Clone, Default)]
struct List {
    /// The rows as last drawn.
    rows: Vec<ActiveRow>,
    /// The pointer or the focus was on them.
    held: bool,
    /// When, to forget both once another page was shown.
    pass: u64,
    all: bool,
}

fn list_id() -> Id {
    Id::unique("active-calls")
}

/// The calls of one pass.
#[derive(Default)]
pub struct Rooms {
    list: List,
}

impl Rooms {
    /// The calls now, without those in `elsewhere`, which the page shows by
    /// their people.
    pub fn read(ui: &Ui, app: &AppCtx, elsewhere: &[(Uuid, Uuid)]) -> Self {
        let id = list_id();
        let mut list = ui.data(|d| d.get_temp::<List>(id)).unwrap_or_default();
        let pass = ui.ctx().cumulative_pass_nr();
        if pass > list.pass + 1 {
            list = List::default();
        }
        list.pass = pass;
        let joined = app.call.with_state(session::joined);
        let mut calls = app.client.with_state(|s| s.active_calls(joined));
        calls.retain(|call| !elsewhere.contains(&(call.server, call.channel)));
        list.rows = if list.held {
            held_rows(std::mem::take(&mut list.rows), calls)
        } else {
            fresh_rows(calls)
        };
        if list.rows.is_empty() {
            ui.data_mut(|d| d.remove_temp::<List>(id));
        }
        Self { list }
    }

    pub fn is_empty(&self) -> bool {
        self.list.rows.is_empty()
    }

    pub fn show(&self, ui: &mut Ui, app: &mut AppCtx, width: f32) {
        if self.is_empty() {
            return;
        }
        let mut list = self.list.clone();
        let shown = if list.all { list.rows.len() } else { SHOWN };
        let top = ui.cursor().min;
        let mut focus = false;
        let mut go: Option<ActiveRow> = None;
        for row in list.rows.iter().take(shown) {
            let button = row_ui(ui, app, row, width);
            focus |= button.has_focus();
            if button.clicked() {
                go = Some(row.clone());
            }
        }
        let area = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
        let held = focus || ui.rect_contains_pointer(area);
        if held != list.held {
            list.held = held;
            ui.ctx().request_repaint();
        }
        if list.rows.len() > SHOWN {
            ui.add_space(8.0);
            let label = if list.all {
                t::active_fewer()
            } else {
                t::active_all()
            };
            if ui.add(Button::new(label).small().ghost()).clicked() {
                list.all = !list.all;
            }
        }
        ui.data_mut(|d| d.insert_temp(list_id(), list));

        if let Some(ActiveRow { call, ended }) = go {
            let way = if ended {
                Entry::Open
            } else {
                entry::entry(app, call.server, call.channel, &call.watch).0
            };
            entry::enter(ui.ctx(), app, way, call.server, call.channel, &call.watch);
        }
    }
}

/// One call: the speaker, the channel over its server, who is there, and
/// the way in. Returns its button.
fn row_ui(ui: &mut Ui, app: &AppCtx, row: &ActiveRow, width: f32) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ActiveRow { call, ended } = row;
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let mid = rect.center().y;
    let id = Id::unique(("active-call", call.server, call.channel));
    let painter = ui.painter().clone();
    icons::paint(
        &painter,
        Icon::Speaker,
        pos2(rect.left(), mid - 9.0),
        18.0,
        if *ended { c.muted } else { c.online_text },
    );
    let left = rect.left() + 18.0 + 12.0;

    let label = if *ended {
        servers::overview_open()
    } else {
        entry::entry(app, call.server, call.channel, &call.watch).1
    };
    let button = Button::new(label).small();
    let button_w = button.natural_width(ui);
    let at = Rect::from_min_size(
        pos2(rect.right() - button_w, mid - 16.0),
        vec2(button_w, 32.0),
    );

    let mut right = at.left() - 12.0;
    if !ended {
        let room = ((right - left - TEXT_MIN) / (AVATAR + AVATAR_GAP)).max(0.0) as usize;
        let people = &call.people[..call.people.len().min(AVATARS).min(room)];
        right -= people.len() as f32 * (AVATAR + AVATAR_GAP);
        for (i, person) in people.iter().enumerate() {
            let x = right + AVATAR_GAP + i as f32 * (AVATAR + AVATAR_GAP);
            let at = Rect::from_min_size(pos2(x, mid - AVATAR / 2.0), Vec2::splat(AVATAR));
            common::avatar(
                ui,
                app.images,
                at,
                Some(person.id),
                &person.name,
                person.avatar_url.as_deref(),
                10.0,
                1.0,
                c.bg,
            );
            let seen = ui.interact(at, id.with(person.id), Sense::hover());
            crate::widgets::announce(&seen, egui::Role::Label, &person.name);
            seen.on_hover_text(&person.name);
        }
        right -= 8.0;
    }

    let badge = (call.live && !ended).then(|| {
        Block::single(
            ui,
            // i18n-ok: as on the web, the same in every language.
            "LIVE",
            text::CAPS,
            c.on_live,
        )
    });
    let badge_w = badge.as_ref().map_or(0.0, |b| 8.0 + b.width() + 12.0);
    let name = line(
        ui,
        &call.channel_name,
        text::BODY.weight(600.0),
        if *ended { c.muted } else { c.text },
        (right - left - badge_w).max(0.0),
    );
    paint_mid(&painter, &name, left, mid - 9.0);
    if let Some(badge) = &badge {
        let tag = Rect::from_min_size(
            pos2(left + name.width() + 8.0, mid - 18.0),
            vec2(badge.width() + 12.0, 18.0),
        );
        painter.rect_filled(tag, corner(theme.radius.xs), c.live);
        paint_mid(&painter, badge, tag.left() + 6.0, tag.center().y);
    }
    let count = if *ended {
        t::active_ended().to_owned()
    } else {
        servers::overview_call_people(call.count as u64)
    };
    let under = format!("{}, {count}", call.server_name);
    let detail = line(ui, &under, text::META, c.muted, right - left);
    paint_mid(&painter, &detail, left, mid + 10.0);
    for (part, text, y) in [("name", &call.channel_name, -19.0), ("under", &under, 1.0)] {
        let at = Rect::from_min_size(pos2(left, mid + y), vec2((right - left).max(0.0), 18.0));
        let read = ui.interact(at, id.with(part), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, text);
    }
    // Its own id: the focus stays on it as rows come and go.
    ui.push_id(id, |ui| ui.put(at, button)).inner
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use gelabber_call::{Call, CallState, CallStatus};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::app::testkit::{
        FakeApi, HOME, LENA, Reply, click_role, launcher, wait_for, wait_for_path, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::shell::overlays;
    use crate::setup::Launcher;

    /// "Spieleabend", beside the stand-in's "Wohnzimmer", whose voice
    /// channel is "Wohnzimmer" too.
    const EVENING: &str = "00000000-0000-4000-8000-0000000000a2";
    const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
    const KINO: &str = "00000000-0000-4000-8000-0000000000e1";
    const GARTEN: &str = "00000000-0000-4000-8000-0000000000e2";
    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
    const MIRA: &str = "00000000-0000-4000-8000-00000000007d";
    const KIRA: &str = "00000000-0000-4000-8000-00000000007e";
    const DM: &str = "00000000-0000-4000-8000-0000000000f1";

    type H = Harness<'static, Launcher>;

    fn id(text: &str) -> Uuid {
        text.parse().expect("an id")
    }

    /// Two servers with Lena, Jonas, Mira and Kira; Mira is a friend, and Jonas
    /// wrote a direct message. Into Spieleabend Lena may join with
    /// `may_join`.
    fn two_servers(may_join: bool) -> FakeApi {
        FakeApi::with_gateway(true, move |method, path, _| {
            let person = |id: &str, name: &str| {
                json!({"id": id, "name": name,
                "username": name.to_lowercase(), "avatar_url": null})
            };
            match (method, path) {
                ("GET", "/servers") => {
                    let mut servers = workspace(method, path)?.body;
                    let mut evening = servers[0].clone();
                    as_evening(&mut evening, may_join);
                    servers.as_array_mut()?.push(evening);
                    Some(Reply::json(servers))
                }
                ("GET", p)
                    if p == format!("/servers/{HOME}") || p == format!("/servers/{EVENING}") =>
                {
                    let mut detail = workspace(method, &format!("/servers/{HOME}"))?.body;
                    for (id, name) in [(JONAS, "Jonas"), (MIRA, "Mira"), (KIRA, "Kira")] {
                        let mut member = detail["members"][0].clone();
                        member["user_id"] = json!(id);
                        member["name"] = json!(name);
                        member["username"] = json!(name.to_lowercase());
                        member["role"] = json!("member");
                        detail["members"].as_array_mut()?.push(member);
                    }
                    if p.ends_with(EVENING) {
                        as_evening(&mut detail, may_join);
                        let voice = detail["channels"][1].clone();
                        let channels = [(KINO, "Kino"), (GARTEN, "Garten")].map(|(id, name)| {
                            let mut channel = voice.clone();
                            channel["id"] = json!(id);
                            channel["name"] = json!(name);
                            channel["server_id"] = json!(EVENING);
                            channel["category_id"] = Value::Null;
                            channel
                        });
                        detail["channels"] = json!(channels);
                        detail["categories"] = json!([]);
                    }
                    Some(Reply::json(detail))
                }
                ("GET", "/friends") => Some(Reply::json(json!({
                    "friends": [{"user": person(MIRA, "Mira"),
                        "since": "2026-01-01T00:00:00Z", "status": "o"}],
                    "incoming": [], "outgoing": []
                }))),
                ("GET", "/users/me/blocks") => Some(Reply::json(json!([]))),
                ("GET", "/dms") => Some(Reply::json(json!([{
                    "id": DM, "kind": "dm", "callable": false, "peer": person(JONAS, "Jonas"),
                    "created_at": "2026-01-01T00:00:00Z"
                }]))),
                _ => workspace(method, path),
            }
        })
    }

    fn as_evening(server: &mut Value, may_join: bool) {
        server["id"] = json!(EVENING);
        server["name"] = json!("Spieleabend");
        server["role"] = json!("member");
        server["permissions"] = if may_join {
            json!(["view_channels", "join_voice"])
        } else {
            json!(["view_channels"])
        };
    }

    /// Who sits where in `server`: person, channel, live.
    fn seated(api: &FakeApi, server: &str, seats: &[(&str, &str, bool)]) {
        let snap: Vec<Value> = seats
            .iter()
            .map(|(user, channel, live)| json!({"u": user, "c": channel, "s": live}))
            .collect();
        api.gateway
            .push(json!({"op": "sig", "t": "r", "s": server, "snap": snap}));
    }

    /// The friends page, hearing both servers. Its call counts the joins
    /// and starts none.
    fn open(api: &FakeApi) -> (H, Call) {
        let mut h = launcher(api, "/d/friends");
        wait_for(&mut h, "the friends and both servers' calls", |h| {
            h.query_by_label("@mira").is_some()
                && api.gateway.subscribed(HOME, None)
                && api.gateway.subscribed(EVENING, None)
        });
        let call = h.state_mut().app().expect("the app").call().clone();
        call.count_joins_only();
        (h, call)
    }

    const WAYS_IN: [&str; 5] = [
        "Beitreten",
        "Zuschauen",
        "Öffnen",
        "Zum Anruf",
        "Hierher wechseln",
    ];

    /// The rows from the top: their channel and their button. A friend's row
    /// names the channel after its server.
    fn rows(h: &Harness<'_, Launcher>) -> Vec<(String, String)> {
        let mut buttons: Vec<(f32, &str)> = WAYS_IN
            .iter()
            .flat_map(|word| {
                h.query_all_by_role_and_label(Role::Button, word)
                    .map(|n| (n.rect().center().y, *word))
            })
            .collect();
        buttons.sort_by(|a, b| a.0.total_cmp(&b.0));
        buttons
            .into_iter()
            .map(|(y, word)| {
                let channel = ["Wohnzimmer", "Kino", "Garten"]
                    .into_iter()
                    .find(|name| {
                        let friend = |server: &str| format!("{server}, {name}");
                        [
                            (*name).to_owned(),
                            friend("Wohnzimmer"),
                            friend("Spieleabend"),
                        ]
                        .iter()
                        .any(|said| {
                            h.query_all_by_role_and_label(Role::Label, said)
                                .any(|n| (n.rect().center().y - y).abs() < 28.0)
                        })
                    })
                    .unwrap_or("?");
                (channel.to_owned(), word.to_owned())
            })
            .collect()
    }

    fn wait_for_rows(h: &mut H, expected: &[(&str, &str)]) {
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(channel, word)| ((*channel).to_owned(), (*word).to_owned()))
            .collect();
        wait_for(h, &format!("{expected:?}"), |h| rows(h) == expected);
    }

    #[test]
    fn the_friends_page_lists_the_calls_of_every_server() {
        let _config = TempConfig::new("active-calls-list");
        let api = two_servers(true);
        let (mut h, call) = open(&api);
        assert!(h.query_by_label("Im Gespräch").is_none());
        seated(&api, HOME, &[(JONAS, LOUNGE, false)]);
        seated(&api, EVENING, &[(MIRA, KINO, true), (JONAS, KINO, false)]);
        wait_for_rows(
            &mut h,
            &[("Kino", "Zuschauen"), ("Wohnzimmer", "Beitreten")],
        );
        // The buttons come before the server's details with its names.
        for shown in ["Im Gespräch", "Spieleabend, Kino", "Wohnzimmer, 1 Person"] {
            wait_for(&mut h, shown, |h| h.query_by_label(shown).is_some());
        }
        let jonas = h.query_all_by_role_and_label(Role::Label, "Jonas").count();
        assert_eq!(jonas, 1, "Mira's row stands for her call");

        click_role(&mut h, Role::Button, "Beitreten");
        wait_for_path(&mut h, &format!("/s/{HOME}/c/{LOUNGE}"));
        assert_eq!(call.last_join(), Some((id(HOME), id(LOUNGE), false)));

        h.state_mut().app().expect("the app").navigate("/d/friends");
        click_role(&mut h, Role::Button, "Zuschauen");
        wait_for_path(&mut h, &format!("/s/{EVENING}/c/{KINO}"));
        assert_eq!(call.last_join(), Some((id(EVENING), id(KINO), true)));

        h.state_mut().app().expect("the app").navigate("/d/friends");
        h.hover_at(egui::pos2(4.0, 4.0));
        seated(&api, HOME, &[]);
        seated(&api, EVENING, &[]);
        wait_for(&mut h, "no call", |h| {
            h.query_by_label("@mira").is_some() && h.query_by_label("Im Gespräch").is_none()
        });
    }

    #[test]
    fn the_own_call_and_one_without_the_right_to_join_are_only_opened() {
        let _config = TempConfig::new("active-calls-open");
        let api = two_servers(false);
        let (mut h, call) = open(&api);
        call.set_state(CallState {
            status: CallStatus::Connected,
            server: Some(id(HOME)),
            channel: Some(id(LOUNGE)),
            ..CallState::default()
        });
        seated(&api, HOME, &[(LENA, LOUNGE, false), (JONAS, LOUNGE, false)]);
        seated(&api, EVENING, &[(JONAS, KINO, false)]);
        wait_for_rows(&mut h, &[("Wohnzimmer", "Zum Anruf"), ("Kino", "Öffnen")]);
        click_role(&mut h, Role::Button, "Öffnen");
        wait_for_path(&mut h, &format!("/s/{EVENING}/c/{KINO}"));
        assert_eq!(call.join_attempts(), 0);
    }

    #[test]
    fn the_rows_keep_their_places_under_the_pointer() {
        let _config = TempConfig::new("active-calls-held");
        let api = two_servers(true);
        let (mut h, _call) = open(&api);
        seated(&api, HOME, &[(JONAS, LOUNGE, false), (KIRA, LOUNGE, false)]);
        seated(&api, EVENING, &[(JONAS, GARTEN, false)]);
        wait_for_rows(
            &mut h,
            &[("Wohnzimmer", "Beitreten"), ("Garten", "Beitreten")],
        );
        let first = h.get_by_label("Wohnzimmer, 2 Personen").rect().center();
        h.hover_at(first);
        h.run_steps(3);
        seated(&api, HOME, &[]);
        seated(&api, EVENING, &[(JONAS, GARTEN, false), (KIRA, KINO, true)]);
        wait_for_rows(
            &mut h,
            &[
                ("Wohnzimmer", "Öffnen"),
                ("Garten", "Beitreten"),
                ("Kino", "Zuschauen"),
            ],
        );
        h.get_by_label("Wohnzimmer, Beendet");
        h.hover_at(egui::pos2(4.0, 4.0));
        wait_for_rows(&mut h, &[("Kino", "Zuschauen"), ("Garten", "Beitreten")]);
    }

    #[test]
    fn a_friends_row_says_where_they_are() {
        let _config = TempConfig::new("active-calls-friend");
        let api = two_servers(true);
        let (mut h, _call) = open(&api);
        seated(&api, HOME, &[(MIRA, LOUNGE, false)]);
        wait_for(&mut h, "where Mira is", |h| {
            h.query_by_label("Wohnzimmer, Wohnzimmer").is_some()
        });
    }

    /// The profile from a direct message: the Live goes before the call in
    /// the first server.
    #[test]
    fn the_profile_of_a_direct_message_says_where_they_are_and_joins() {
        let _config = TempConfig::new("active-calls-profile");
        let api = two_servers(true);
        let (mut h, call) = open(&api);
        seated(&api, HOME, &[(JONAS, LOUNGE, false)]);
        overlays::open_user(&h.ctx.clone(), id(JONAS));
        let place = "In Wohnzimmer · Wohnzimmer";
        wait_for(&mut h, place, |h| {
            h.query_by_role_and_label(Role::Link, place).is_some()
        });
        seated(&api, EVENING, &[(JONAS, KINO, true)]);
        let place = "Live in Kino · Spieleabend";
        wait_for(&mut h, place, |h| {
            h.query_by_role_and_label(Role::Link, place).is_some()
        });
        seated(&api, EVENING, &[]);
        let place = "In Wohnzimmer · Wohnzimmer";
        wait_for(&mut h, place, |h| {
            h.query_by_role_and_label(Role::Link, place).is_some()
        });
        wait_until_idle(&mut h);
        let link = h.get_by_role_and_label(Role::Link, place).rect();
        let button = h
            .query_all_by_role_and_label(Role::Button, "Beitreten")
            .map(|n| n.rect())
            .find(|r| (r.center().y - link.center().y).abs() < 2.0)
            .expect("beside the channel");
        crate::app::testkit::press_at(&mut h, button.center());
        wait_for_path(&mut h, &format!("/s/{HOME}/c/{LOUNGE}"));
        assert_eq!(call.last_join(), Some((id(HOME), id(LOUNGE), false)));
    }
}
