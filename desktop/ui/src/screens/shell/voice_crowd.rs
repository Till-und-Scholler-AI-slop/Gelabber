//! A voice channel's people in one row of the channel list (web
//! VoiceCrowdRow.tsx), where they are many (GEL-165) or the user wants
//! avatars only (GEL-182): overlapping avatars and "+n", which open the
//! names and fold them again.

use egui::{Id, Rect, Ui, Vec2, pos2};
use gelabber_i18n::shell;
use uuid::Uuid;

use super::channel_sidebar::{RowKeys, Seat};
use super::common::{self, line, paint_mid};
use super::state;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::voice::look::{Voice, speaking as ring_of, speaking_ring};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

/// Up to this many people are listed by name.
pub(super) const NAMED_MAX: usize = 8;
/// The avatars before "+n".
const FACES: usize = 8;
const FACE: f32 = 20.0;
/// From one avatar to the next, which overlaps it.
const STEP: f32 = 14.0;

pub(super) struct Crowd {
    pub channel: Uuid,
    /// In the list's order.
    pub seats: Vec<Seat>,
    /// Unfolded: the people follow by name.
    pub open: bool,
    /// The server shows "avatars only": the row says their names.
    pub named: bool,
}

pub(super) fn row_id(channel: Uuid) -> Id {
    Id::unique(("voice-crowd", channel))
}

pub(super) fn is_open(ctx: &egui::Context, channel: Uuid) -> bool {
    state::with(ctx, |s| s.open_crowds.contains(&channel))
}

fn toggle(ctx: &egui::Context, channel: Uuid) {
    state::with(ctx, |s| {
        if !s.open_crowds.remove(&channel) {
            s.open_crowds.insert(channel);
        }
    });
    ctx.request_repaint();
}

/// Who is live stands first, the others keep the list's order.
fn live_first(seats: &[Seat]) -> Vec<Seat> {
    let mut seats = seats.to_vec();
    seats.sort_by_key(|seat| !seat.live);
    seats
}

/// "12 Personen, 2 sprechen, Live"; with `names` "2 Personen: Ada, Bob".
fn label(people: usize, names: &[String], speaking: usize, live: bool) -> String {
    let mut label = shell::rail_call_count(people as u64);
    if !names.is_empty() {
        label = format!("{label}: {}", names.join(", "));
    }
    if speaking > 0 {
        label += ", ";
        label += &shell::participant_crowd_speaking(speaking as u64);
    }
    if live {
        label += ", Live";
    }
    label
}

pub(super) fn row(
    ui: &mut Ui,
    app: &AppCtx,
    theme: &Theme,
    row: Rect,
    detail: &gelabber_client::ServerDetail,
    crowd: &Crowd,
    keys: RowKeys,
) {
    let c = theme.c;
    let id = row_id(crowd.channel);
    let stop = keys.stop == Some(0) || ui.memory(|m| m.has_focus(id));
    let left = row.left() + 36.0;
    let mid = row.center().y;
    let face = |i: usize| {
        Rect::from_min_size(
            pos2(left + STEP * i as f32, mid - FACE / 2.0),
            Vec2::splat(FACE),
        )
    };
    let seats = live_first(&crowd.seats);
    let shown = seats.len().min(FACES);
    let names: Vec<String> = if crowd.named && !crowd.open {
        let name = |seat: &Seat| {
            let member = detail.members.iter().find(|m| m.user_id == seat.user);
            let name = |m| app.client.with_state(|s| s.shown_member(m).name.to_owned());
            member.map_or_else(|| shell::someone().to_owned(), name)
        };
        seats.iter().map(name).collect()
    } else {
        Vec::new()
    };
    let response = common::click_stop(ui, row, id, stop);
    // The face under the pointer; each one covers the end of the one before.
    let pointed = response.hover_pos().and_then(|at| {
        let on = |i: &usize| face(*i).x_range().contains(at.x);
        (0..=shown).rev().find(on)
    });
    let pointed = pointed.map(|i| match names.get(i) {
        Some(name) if i < shown => name.clone(),
        _ => names.get(shown..).unwrap_or_default().join(", "),
    });
    let response = match pointed.filter(|names| !names.is_empty()) {
        Some(names) => response.on_hover_text(names),
        None if crowd.open => response.on_hover_text(shell::participant_crowd_fold()),
        None => response.on_hover_text(shell::participant_crowd_open()),
    };
    if response.clicked() {
        toggle(ui.ctx(), crowd.channel);
    }
    let speaks: Vec<bool> = seats.iter().map(|seat| seat.speaks(app)).collect();
    let speaking = speaks.iter().filter(|speaks| **speaks).count();
    let live = seats.iter().any(|seat| seat.live);
    response.widget_info(|| {
        let label = label(seats.len(), &names, speaking, live);
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(crowd.open));

    let painter = ui.painter().clone();
    let fill = crate::widgets::row_fill(&response, false);
    common::fill(&painter, row, theme.radius.sm, fill);
    let under = c.panel.blend(fill);
    common::focus_visible(ui, &response, row, theme.radius.sm);
    if crowd.open {
        let count = line(
            ui,
            &shell::rail_call_count(seats.len() as u64),
            text::UI.weight(400.0).line_height(1.5),
            c.muted,
            row.right() - 8.0 - left,
        );
        paint_mid(&painter, &count, left, mid);
        let chevron = pos2(left + count.width() + 8.0, mid - 7.0);
        icons::paint_rotated(&painter, Icon::Chevron, chevron, 14.0, c.muted);
        return;
    }

    // Who speaks lies on top, so no neighbour hides a ring.
    let ringed: Vec<Voice> = seats
        .iter()
        .zip(&speaks)
        .map(|(seat, speaks)| ring_of(ui, seat.user, Some(seat.user), *speaks))
        .collect();
    for front in [false, true] {
        for (i, seat) in seats[..shown].iter().enumerate() {
            if (ringed[i].share > 0.0) != front {
                continue;
            }
            let rect = face(i);
            ring(ui, rect, ringed[i], under);
            let member = detail.members.iter().find(|m| m.user_id == seat.user);
            common::avatar(
                ui,
                app.images,
                rect,
                Some(seat.user),
                member.map_or(shell::someone(), |m| m.name.as_str()),
                member.and_then(|m| m.server_avatar()),
                9.0,
                1.0,
                under,
            );
        }
        let hidden = &ringed[shown..];
        let loudest = hidden.iter().copied();
        let loudest = loudest.fold(Voice::SILENT, |a, b| if b.share > a.share { b } else { a });
        if !hidden.is_empty() && (loudest.share > 0.0) == front {
            let style = text::TIME.weight(600.0);
            let more = Block::single(ui, &format!("+{}", hidden.len()), style, c.muted);
            let mut pill = face(shown);
            pill.set_width((more.width() + 10.0).max(FACE));
            ring(ui, pill, loudest, under);
            painter.rect_filled(pill, corner(FACE / 2.0), c.surface);
            let x = pill.center().x - more.width() / 2.0;
            paint_mid(&painter, &more, x, mid);
        }
    }
    if live {
        let at = pos2(row.right() - 8.0 - 13.0, mid - 6.5);
        icons::paint(&painter, Icon::Live, at, 13.0, c.live_text);
    }
}

/// What sets `rect` apart from its neighbours: the speaking ring, or a gap
/// in the row's fill.
fn ring(ui: &Ui, rect: Rect, speaking: Voice, under: egui::Color32) {
    if speaking.share > 0.0 {
        speaking_ring(ui, ui.painter(), rect, true, speaking);
    } else {
        let rect = rect.expand(2.0);
        ui.painter()
            .rect_filled(rect, corner(rect.height() / 2.0), under);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_call::{CallState, CallStatus, Participant};
    use serde_json::{Value, json};

    use crate::Launcher;
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, Reply, click_role, focused_label, launcher, wait_for, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::prefs;

    const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
    const NAMES: [&str; 12] = [
        "Ada", "Bob", "Cem", "Dora", "Emil", "Finn", "Greta", "Hana", "Ida", "Jan", "Kim", "Lea",
    ];

    fn person(n: usize) -> Uuid {
        Uuid::from_u128(0x100 + n as u128)
    }

    /// The stand-in workspace with the [`NAMES`] as members too.
    fn with_names(method: &str, path: &str) -> Option<Reply> {
        let mut reply = workspace(method, path)?;
        if path == format!("/servers/{HOME}") {
            let members = reply.body["members"].as_array_mut()?;
            for (n, name) in NAMES.iter().enumerate() {
                let mut member = members[0].clone();
                member["user_id"] = json!(person(n));
                member["name"] = json!(name);
                member["username"] = json!(name.to_lowercase());
                member["role"] = json!("member");
                members.push(member);
            }
        }
        Some(reply)
    }

    fn api() -> FakeApi {
        FakeApi::with_gateway(true, |method, path, _| with_names(method, path))
    }

    /// The app on #allgemein once it follows the server's voice channels.
    fn open(api: &FakeApi) -> Harness<'static, Launcher> {
        let mut h = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the sidebar and its subscription", |h| {
            h.query_by_label("musik").is_some() && api.gateway.subscribed(HOME, None)
        });
        h
    }

    /// The gateway's snapshot: the first `count` people sit in the voice
    /// channel; `flags` are added to a person's entry.
    fn seated(api: &FakeApi, count: usize, flags: &[(usize, Value)]) {
        let snap: Vec<Value> = (0..count)
            .map(|n| {
                let mut entry = json!({"u": person(n), "c": VOICE, "v": false});
                for (_, more) in flags.iter().filter(|(of, _)| *of == n) {
                    entry
                        .as_object_mut()
                        .unwrap()
                        .extend(more.as_object().unwrap().clone());
                }
                entry
            })
            .collect();
        api.gateway
            .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap}));
    }

    fn button(h: &Harness<'_, Launcher>, label: &str) -> bool {
        h.query_by_role_and_label(Role::Button, label).is_some()
    }

    /// How many of the [`NAMES`] have a row.
    fn named(h: &Harness<'_, Launcher>) -> usize {
        NAMES.iter().filter(|name| button(h, name)).count()
    }

    #[test]
    fn more_than_eight_people_fold_into_one_row() {
        let _config = TempConfig::new("crowd-fold");
        let api = api();
        let mut h = open(&api);
        seated(&api, 8, &[]);
        wait_for(&mut h, "8 names", |h| named(h) == 8);
        assert!(!button(&h, "8 Personen"));
        seated(&api, 9, &[]);
        wait_for(&mut h, "the row of avatars", |h| button(h, "9 Personen"));
        assert_eq!(named(&h), 0);

        let expanded = |h: &Harness<'_, Launcher>| {
            h.get_by_role_and_label(Role::Button, "9 Personen")
                .accesskit_node()
                .data()
                .is_expanded()
        };
        assert_eq!(expanded(&h), Some(false));
        click_role(&mut h, Role::Button, "9 Personen");
        wait_for(&mut h, "9 names", |h| named(h) == 9);
        assert_eq!(expanded(&h), Some(true));
        click_role(&mut h, Role::Button, "9 Personen");
        wait_for(&mut h, "the names to fold", |h| named(h) == 0);
        assert!(button(&h, "9 Personen"));
    }

    /// GEL-94: a face is the picture the member set for this server, else
    /// their account's.
    #[test]
    fn the_faces_are_the_servers_pictures() {
        const FILE: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        let _config = TempConfig::new("crowd-pictures");
        let account = |n: usize| format!("/api/avatars/{}/{FILE}", person(n));
        let there = format!("/api/server-avatars/{HOME}/{}/{FILE}", person(0));
        let own = there.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            let mut reply = with_names(method, path)?;
            if path == format!("/servers/{HOME}") {
                for member in reply.body["members"].as_array_mut()? {
                    for n in [0, 1] {
                        if member["user_id"] == json!(person(n)) {
                            member["avatar_url"] = json!(account(n));
                        }
                    }
                    if member["user_id"] == json!(person(0)) {
                        member["server_avatar_url"] = json!(own);
                    }
                }
            }
            Some(reply)
        });
        // Without the member list only the row draws the two.
        let mut h = launcher(&api, "/d/friends");
        crate::screens::layout::set_members_visible(&h.ctx, false);
        let channel = format!("/s/{HOME}/c/{ALLGEMEIN}");
        wait_for(&mut h, "the app", |h| button(h, "Einstellungen"));
        h.state_mut().app().expect("the app").navigate(&channel);
        wait_for(&mut h, "the sidebar and its subscription", |h| {
            h.query_by_label("musik").is_some() && api.gateway.subscribed(HOME, None)
        });
        seated(&api, 9, &[]);
        wait_for(&mut h, "the row of avatars", |h| button(h, "9 Personen"));
        let asked = |url: &str| api.asked_starting(&format!("GET {url}"));
        wait_for(&mut h, "both pictures", |_| {
            asked(&there) && asked(&account(1))
        });
        assert!(!asked(&account(0)));
    }

    #[test]
    fn the_keyboard_reaches_the_row_and_stays_on_it() {
        let _config = TempConfig::new("crowd-keys");
        let api = api();
        let mut h = open(&api);
        seated(&api, 9, &[]);
        wait_for(&mut h, "the row of avatars", |h| button(h, "9 Personen"));
        h.ctx.memory_mut(|m| {
            m.request_focus(Id::unique(("channel-row", VOICE.parse::<Uuid>().unwrap())))
        });
        h.run_steps(2);
        h.key_press(egui::Key::ArrowDown);
        h.run_steps(2);
        assert_eq!(focused_label(&h).as_deref(), Some("9 Personen"));
        h.key_press(egui::Key::Enter);
        wait_for(&mut h, "9 names", |h| named(h) == 9);
        assert_eq!(focused_label(&h).as_deref(), Some("9 Personen"));
        h.key_press(egui::Key::Space);
        wait_for(&mut h, "the names to fold", |h| named(h) == 0);
        assert_eq!(focused_label(&h).as_deref(), Some("9 Personen"));
    }

    #[test]
    fn the_setting_names_everyone() {
        let _config = TempConfig::new("crowd-setting");
        let api = api();
        let mut h = open(&api);
        prefs::update(&h.ctx, |p| p.participant_names = true);
        seated(&api, 9, &[]);
        wait_for(&mut h, "9 names", |h| named(h) == 9);
        assert!(!button(&h, "9 Personen"));
    }

    /// GEL-182: avatars only, however few; their names are read out and stand
    /// in the tooltips. A click still opens them.
    #[test]
    fn avatars_only_leaves_the_names_to_tooltips() {
        let _config = TempConfig::new("crowd-avatars-only");
        let api = api();
        let mut h = open(&api);
        // It holds against the setting for the whole app.
        prefs::update(&h.ctx, |p| p.participant_names = true);
        seated(&api, 2, &[]);
        wait_for(&mut h, "2 names", |h| named(h) == 2);
        click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
        crate::app::testkit::choose(&mut h, &["Ansicht", "Leute nur als Gesichter"]);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        wait_for(&mut h, "the row of avatars", |h| {
            button(h, "2 Personen: Ada, Bob")
        });
        assert_eq!(named(&h), 0);
        let row = h
            .get_by_role_and_label(Role::Button, "2 Personen: Ada, Bob")
            .rect();
        // egui shows none within 0.1 s of a click.
        h.run_steps(10);
        for (face, name) in ["Ada", "Bob"].into_iter().enumerate() {
            let x = row.left() + 36.0 + STEP * (face as f32 + 0.5);
            h.hover_at(pos2(x, row.center().y));
            wait_for(&mut h, "the tooltip", |h| h.query_by_label(name).is_some());
        }
        click_role(&mut h, Role::Button, "2 Personen: Ada, Bob");
        wait_for(&mut h, "2 names", |h| named(h) == 2);
        assert!(button(&h, "2 Personen"));
    }

    /// Who speaks is counted, behind "+n" too, but nobody muted; with the
    /// own seat in the call.
    #[test]
    fn the_row_says_who_speaks_and_that_someone_is_live() {
        let _config = TempConfig::new("crowd-label");
        let api = api();
        let mut h = open(&api);
        seated(
            &api,
            11,
            &[(2, json!({"m": true})), (5, json!({"s": true, "ls": 1}))],
        );
        wait_for(&mut h, "the Live", |h| button(h, "11 Personen, Live"));
        let call = h.state_mut().app().expect("the app").call().clone();
        call.set_state(CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(VOICE.parse().unwrap()),
            participants: [1, 2, 10]
                .map(|n| Participant {
                    user: person(n),
                    speaking: true,
                    ..Participant::default()
                })
                .into(),
            ..CallState::default()
        });
        wait_for(&mut h, "the speakers", |h| {
            button(h, "12 Personen, 2 sprechen, Live")
        });
    }

    #[test]
    fn who_is_live_comes_first() {
        let seats: Vec<Seat> = (0..5)
            .map(|n| Seat {
                user: person(n),
                occupant: gelabber_client::VoiceOccupant {
                    channel_id: Uuid::nil(),
                    muted: false,
                    deafened: false,
                    moderator_muted: false,
                    moderator_deafened: false,
                    camera: false,
                    seat: None,
                },
                live: n == 1 || n == 3,
            })
            .collect();
        let order: Vec<Uuid> = live_first(&seats).iter().map(|seat| seat.user).collect();
        assert_eq!(order, [1, 3, 0, 2, 4].map(person));
    }
}
