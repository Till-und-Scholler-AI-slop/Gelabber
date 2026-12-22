//! The quick switcher (components/QuickSwitcher.tsx, quickSwitch.ts):
//! every server, channel and DM by typing part of its name, unread first,
//! then the places opened last (GEL-196), and "Alles als gelesen markieren"
//! (GEL-225).

use egui::Ui;
use gelabber_client::{Badge, ChannelKind};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::picker::{self, PickerState, Row, RowIcon};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::initials::{tile_initials, tile_tone};
use crate::route::Route;
use crate::screens::shell::dialogs::{ForeignInvite, InviteError, Linked, read_link};
use crate::screens::shell::{channel_sidebar, common, state};
use crate::text;
use crate::theme::Theme;
use crate::widgets::Modal;

pub struct Switcher {
    picker: PickerState,
    /// Server details were asked for once.
    loading: bool,
}

impl Default for Switcher {
    fn default() -> Self {
        Self {
            picker: PickerState::with_hint(shell::switcher_prefixes()),
            loading: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Server,
    Text,
    Voice,
    Dm,
    Action,
}

impl Kind {
    /// What a query's first character narrows the switcher to.
    fn of_prefix(prefix: char) -> Option<Self> {
        match prefix {
            '#' => Some(Self::Text),
            '!' => Some(Self::Voice),
            '*' => Some(Self::Server),
            '@' => Some(Self::Dm),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Server(Uuid),
    Channel(Uuid, Uuid),
    Dm(Uuid),
    /// "Alles als gelesen markieren" (GEL-225).
    MarkEverythingRead,
}

impl Target {
    /// The channel or DM it opens.
    pub(crate) fn conversation(self) -> Option<Uuid> {
        match self {
            Self::Channel(_, id) | Self::Dm(id) => Some(id),
            Self::Server(_) | Self::MarkEverythingRead => None,
        }
    }
}

pub(crate) struct Entry {
    kind: Kind,
    label: String,
    detail: Option<String>,
    pub(crate) target: Target,
    pub(crate) badge: Badge,
    avatar: Option<String>,
    /// A DM's other person, whose tint its initials sit on.
    person: Option<Uuid>,
    /// A DM's other person: the presence the DM list shows (GEL-164).
    presence: Option<gelabber_client::PresenceStatus>,
}

/// `switchEntries`: "Alles als gelesen markieren" while something is
/// unread, then [`entries_of`].
fn entries(
    s: &gelabber_client::State,
    current: Option<Uuid>,
    now: gelabber_client::Timestamp,
) -> (Vec<Entry>, Vec<Uuid>) {
    let (mut entries, missing) = entries_of(s, current, now);
    if super::notify::anything_unread(s) {
        let action = Entry {
            kind: Kind::Action,
            label: shell::mark_everything_read().into(),
            detail: None,
            target: Target::MarkEverythingRead,
            badge: Badge::default(),
            avatar: None,
            person: None,
            presence: None,
        };
        entries.insert(0, action);
    }
    (entries, missing)
}

/// DMs, then per server its channels and the server; the conversation or
/// server overview open now is left out. Also the servers whose details are
/// missing.
pub(crate) fn entries_of(
    s: &gelabber_client::State,
    current: Option<Uuid>,
    now: gelabber_client::Timestamp,
) -> (Vec<Entry>, Vec<Uuid>) {
    let mut out = Vec::new();
    for conversation in &s.dms {
        let id = conversation.id();
        if Some(id) == current {
            continue;
        }
        let Some((label, avatar)) = s.conversation_face(id) else {
            continue;
        };
        let dm = conversation.as_dm();
        out.push(Entry {
            kind: Kind::Dm,
            label,
            detail: Some(shell::switcher_dm_detail().into()),
            target: Target::Dm(id),
            badge: s.channel_badge(id, now),
            avatar,
            person: dm.map(|dm| dm.peer.id),
            presence: dm
                .filter(|dm| !dm.peer.deleted)
                .map(|dm| s.presence_of(id, dm.peer.id)),
        });
    }
    let mut missing = Vec::new();
    for server in &s.servers {
        let mut total = Badge::default();
        match s.detail(server.id) {
            Some(detail) => {
                for id in channel_sidebar::channel_order(detail) {
                    let Some(ch) = detail.channels.iter().find(|c| c.id == id) else {
                        continue;
                    };
                    let badge = s.channel_badge(id, now);
                    total = total + badge;
                    if Some(id) == current {
                        continue;
                    }
                    out.push(Entry {
                        kind: if ch.kind == ChannelKind::Voice {
                            Kind::Voice
                        } else {
                            Kind::Text
                        },
                        label: ch.name().to_owned(),
                        detail: Some(server.name.clone()),
                        target: Target::Channel(server.id, id),
                        badge,
                        avatar: None,
                        person: None,
                        presence: None,
                    });
                }
            }
            None => missing.push(server.id),
        }
        if Some(server.id) == current {
            continue;
        }
        out.push(Entry {
            kind: Kind::Server,
            label: server.name.clone(),
            detail: Some(shell::switcher_server_detail().into()),
            target: Target::Server(server.id),
            badge: total,
            avatar: server.icon_url.clone(),
            person: None,
            presence: None,
        });
    }
    (out, missing)
}

fn unread_rank(b: Badge) -> u8 {
    if b.count > 0 {
        2
    } else if b.dot {
        1
    } else {
        0
    }
}

/// `rankEntries`: best match first, unread leading among equals, at most 50.
pub(crate) fn rank(entries: Vec<Entry>, query: &str) -> Vec<Entry> {
    let mut scored: Vec<(u8, usize, Entry)> = entries
        .into_iter()
        .enumerate()
        .filter_map(|(i, e)| picker::match_score(query, &e.label).map(|s| (s, i, e)))
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(unread_rank(b.2.badge).cmp(&unread_rank(a.2.badge)))
            .then(b.2.badge.count.cmp(&a.2.badge.count))
            .then(a.1.cmp(&b.1))
    });
    scored.into_iter().take(50).map(|(_, _, e)| e).collect()
}

/// Recent places the empty query lists.
const RECENT_SHOWN: usize = 8;

/// `unsearched`: the entries while nothing is typed. "Alles als gelesen
/// markieren" and what is unread, then the places opened last (`recent`,
/// newest first), then the rest as it comes. Without an unread mark (what is
/// unread is muted) the last place leads and the action follows the recent
/// ones.
fn unsearched(entries: Vec<Entry>, recent: &[Uuid]) -> Vec<Entry> {
    let (unread, read): (Vec<Entry>, Vec<Entry>) = entries
        .into_iter()
        .partition(|entry| unread_rank(entry.badge) > 0);
    let (action, mut rest): (Vec<Entry>, Vec<Entry>) = read
        .into_iter()
        .partition(|entry| entry.kind == Kind::Action);
    let mut visited = Vec::new();
    for id in recent {
        if visited.len() == RECENT_SHOWN {
            break;
        }
        let at = rest
            .iter()
            .position(|entry| entry.target.conversation() == Some(*id));
        visited.extend(at.map(|at| rest.remove(at)));
    }
    let lead = if unread.is_empty() {
        [visited, action, Vec::new()]
    } else {
        [action, rank(unread, ""), visited]
    };
    lead.into_iter().flatten().chain(rest).take(50).collect()
}

/// The places that match `query`: its first character may narrow them to
/// one kind ([`Kind::of_prefix`]).
fn places(mut entries: Vec<Entry>, query: &str, recent: &[Uuid]) -> Vec<Entry> {
    let mut rest = query.chars();
    let kind = rest.next().and_then(Kind::of_prefix);
    let text = if kind.is_some() { rest.as_str() } else { query };
    if let Some(kind) = kind {
        entries.retain(|entry| entry.kind == kind);
    }
    if text.trim().is_empty() {
        unsearched(entries, recent)
    } else {
        rank(entries, text)
    }
}

/// What the switcher lists for a query.
enum Found {
    Place(Entry),
    /// The page of an invite or a template link, which shows first what it
    /// is about.
    Linked(Linked),
    ForeignInvite(ForeignInvite),
}

/// `switcherResults`: the entries that match and, for an invite or a
/// template link, the way to it (`linked`). A link leads. A bare code comes
/// last, as an ordinary word of 12 letters can look like one.
fn results(
    entries: Vec<Entry>,
    query: &str,
    recent: &[Uuid],
    linked: Result<Linked, InviteError>,
) -> Vec<Found> {
    let mut found: Vec<Found> = places(entries, query, recent)
        .into_iter()
        .map(Found::Place)
        .collect();
    match linked {
        Ok(linked) if query.contains('/') => found.insert(0, Found::Linked(linked)),
        Ok(linked) => found.push(Found::Linked(linked)),
        Err(InviteError::Foreign(Some(invite))) => found.insert(0, Found::ForeignInvite(invite)),
        Err(_) => {}
    }
    found
}

fn found_row(found: &Found, theme: &Theme) -> Row {
    let (label, detail, icon) = match found {
        Found::Place(entry) => return row_of(entry, theme),
        Found::Linked(linked) => {
            let (label, code) = match linked {
                Linked::Invite(code) => (shell::switcher_open_invite(), code),
                Linked::Template(code) => (shell::switcher_open_template(), code),
            };
            (label.to_owned(), code.clone(), Icon::Link)
        }
        Found::ForeignInvite(invite) => (
            servers::join_open_foreign(&invite.host),
            servers::join_error_foreign().to_owned(),
            Icon::External,
        ),
    };
    Row {
        label,
        detail: Some(detail),
        note: None,
        trailing: None,
        icon: RowIcon::Glyph(icon),
        badge: Badge::default(),
        checked: None,
        disabled: false,
    }
}

/// An entry's row in the picker: a person's picture carries their presence
/// (GEL-164).
pub(crate) fn row_of(e: &Entry, theme: &Theme) -> Row {
    Row {
        label: if e.kind == Kind::Text {
            format!("#{}", e.label)
        } else {
            e.label.clone()
        },
        detail: e.detail.clone(),
        note: None,
        trailing: None,
        icon: match (e.kind, e.target) {
            (Kind::Dm, _) => RowIcon::Avatar {
                id: e.person,
                name: e.label.clone(),
                url: e.avatar.clone(),
                presence: e.presence.map(common::presence),
            },
            (Kind::Server, Target::Server(id)) => RowIcon::Tile {
                initials: tile_initials(&e.label),
                tint: theme.tile(tile_tone(&id.to_string())),
                url: e.avatar.clone(),
            },
            (Kind::Voice, _) => RowIcon::Glyph(Icon::Speaker),
            (Kind::Action, _) => RowIcon::Glyph(Icon::CheckCheck),
            _ => RowIcon::Glyph(Icon::Hash),
        },
        // A voice channel's badge is that of its chat (GEL-211), as its
        // row in the channel list shows it.
        badge: e.badge,
        checked: None,
        disabled: false,
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut Switcher) -> bool {
    let ctx = ui.ctx().clone();
    let current = match app.nav.route() {
        Route::Channel(_, id) | Route::Dm(id) | Route::Server(id) => Some(*id),
        _ => None,
    };
    let now = chrono::Utc::now();
    let ((all, missing), user) = app
        .client
        .with_state(|s| (entries(s, current, now), s.me().map(|me| me.id)));
    if !s.loading {
        s.loading = true;
        for id in missing {
            app.client.refresh_server(id);
        }
    }
    let linked = read_link(app.client.http(), &s.picker.query);
    let recent = state::memory(&ctx, user).recent;
    let found = results(all, &s.picker.query, &recent, linked);
    let theme = Theme::of(&ctx);
    let rows: Vec<Row> = found.iter().map(|f| found_row(f, &theme)).collect();
    let empty = shell::switcher_empty(s.picker.query.trim());
    let mut picked = None;
    let output = Modal::new("quick-switcher", shell::switcher_title()).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            picked = picker::show(
                ui,
                app.images,
                "quick-switcher",
                &mut s.picker,
                shell::switcher_label(),
                shell::switcher_placeholder(),
                &rows,
                &empty,
                false,
            );
            // The hint: body gap 20 + margin-top 12.
            ui.add_space(32.0);
            text::label(ui, shell::switcher_hint(), text::META, theme.c.muted);
        },
        None,
    );
    if let Some(i) = picked {
        match &found[i] {
            Found::Place(entry) => go(ui, app, entry.target),
            Found::Linked(linked) => app.nav.navigate(&linked.path()),
            Found::ForeignInvite(invite) => crate::platform::open_link(&ctx, &invite.url),
        }
        return false;
    }
    !output.close_requested
}

fn go(ui: &Ui, app: &mut AppCtx, target: Target) {
    match target {
        Target::Dm(c) => app.nav.navigate(&format!("/d/{c}")),
        Target::Channel(s, c) => app.nav.navigate(&format!("/s/{s}/c/{c}")),
        Target::Server(server) => open_server(ui.ctx(), app, server),
        Target::MarkEverythingRead => super::notify::mark_everything_read(app.client),
    }
}

/// Opens `server` at the channel last open there, or at its overview while
/// someone is in its voice rooms (`railChannel`).
pub(super) fn open_server(ctx: &egui::Context, app: &mut AppCtx, server: Uuid) {
    let user = app.client.with_state(|s| s.me().map(|m| m.id));
    let in_voice = app
        .client
        .with_state(|s| s.voice.get(&server).is_some_and(|r| !r.is_empty()));
    let last = (!in_voice)
        .then(|| state::memory(ctx, user).channels.get(&server).copied())
        .flatten();
    match last {
        Some(c) => app.nav.navigate(&format!("/s/{server}/c/{c}")),
        None => app.nav.navigate(&format!("/s/{server}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::shell::dialogs::parse_invite;

    fn entry(label: &str, count: i64, dot: bool) -> Entry {
        Entry {
            kind: Kind::Text,
            label: label.into(),
            detail: None,
            target: Target::Dm(Uuid::nil()),
            badge: Badge { count, dot },
            avatar: None,
            person: None,
            presence: None,
        }
    }

    /// A person's row carries the presence their DM shows (GEL-164); channels
    /// carry none.
    #[test]
    fn a_person_carries_their_presence_into_the_row() {
        use crate::widgets::Presence;
        use gelabber_client::PresenceStatus;
        let dm: Uuid = "00000000-0000-4000-8000-0000000000d1".parse().unwrap();
        let peer: Uuid = "00000000-0000-4000-8000-00000000007c".parse().unwrap();
        let mut s = gelabber_client::State::default();
        s.dms.push(
            serde_json::from_value(serde_json::json!({
                "id": dm, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": peer, "name": "Jonas", "avatar_url": null}
            }))
            .unwrap(),
        );
        let now = chrono::Utc::now();
        let theme = Theme::dark();
        let shown = |s: &gelabber_client::State| {
            let (entries, _) = entries_of(s, None, now);
            assert_eq!(entries.len(), 1);
            match row_of(&entries[0], &theme).icon {
                RowIcon::Avatar { presence, .. } => presence,
                _ => panic!("a person's row shows their picture"),
            }
        };
        assert_eq!(shown(&s), Some(Presence::Offline));
        s.apply_presence(dm, Some(peer), Some(PresenceStatus::Idle), None);
        assert_eq!(shown(&s), Some(Presence::Away));
        s.apply_presence(dm, Some(peer), Some(PresenceStatus::Dnd), None);
        assert_eq!(shown(&s), Some(Presence::Dnd));
        // The open conversation is left out.
        assert!(entries_of(&s, Some(dm), now).0.is_empty());
        assert!(matches!(
            row_of(&entry("allgemein", 0, false), &theme).icon,
            RowIcon::Glyph(_)
        ));
    }

    #[test]
    fn unread_leads_among_equals() {
        let ranked = rank(
            vec![
                entry("allgemein", 0, false),
                entry("spiele", 0, true),
                entry("Jonas", 1, false),
            ],
            "",
        );
        let labels: Vec<&str> = ranked.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["Jonas", "spiele", "allgemein"]);
        let ranked = rank(
            vec![entry("musik", 0, true), entry("spiele", 0, false)],
            "s",
        );
        assert_eq!(ranked[0].label, "spiele");
    }

    /// Channels `0…`, each with its own id, named as `names`.
    fn channels(names: &[&str]) -> Vec<Entry> {
        names
            .iter()
            .enumerate()
            .map(|(n, name)| Entry {
                target: Target::Channel(Uuid::nil(), id(n)),
                ..entry(name, 0, false)
            })
            .collect()
    }

    fn id(n: usize) -> Uuid {
        Uuid::from_u128(n as u128 + 1)
    }

    fn mark_read() -> Entry {
        Entry {
            kind: Kind::Action,
            target: Target::MarkEverythingRead,
            ..entry("alles gelesen", 0, false)
        }
    }

    fn listed(entries: Vec<Entry>, query: &str, recent: &[Uuid]) -> Vec<String> {
        places(entries, query, recent)
            .into_iter()
            .map(|entry| entry.label)
            .collect()
    }

    /// GEL-196: with nothing unread the place opened last leads, places that
    /// are gone are skipped, and the rest follows as it comes.
    #[test]
    fn the_last_place_leads_when_nothing_is_unread() {
        let entries = channels(&["a", "b", "c", "d"]);
        assert_eq!(
            listed(entries, "", &[id(3), id(99), id(1)]),
            ["d", "b", "a", "c"]
        );
        // What is unread is muted: nothing marks it.
        let mut entries = channels(&["a", "b"]);
        entries.insert(0, mark_read());
        assert_eq!(listed(entries, "", &[id(1)]), ["b", "alles gelesen", "a"]);
    }

    #[test]
    fn recent_places_follow_what_is_unread() {
        let mut entries = channels(&["a", "b", "c", "d"]);
        entries[1].badge.dot = true;
        entries[3].badge.count = 1;
        entries.insert(0, mark_read());
        assert_eq!(
            listed(entries, "", &[id(1), id(2)]),
            ["alles gelesen", "d", "b", "c", "a"]
        );
    }

    #[test]
    fn at_most_eight_recent_places_lead() {
        let names: Vec<String> = (0..10).map(|n| format!("c{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let newest_first: Vec<Uuid> = (0..10).rev().map(id).collect();
        let found = listed(channels(&names), "", &newest_first);
        assert_eq!(
            found,
            ["c9", "c8", "c7", "c6", "c5", "c4", "c3", "c2", "c0", "c1"]
        );
        // A typed word goes by the name alone.
        assert_eq!(
            listed(channels(&["spiele", "sport"]), "sp", &[id(1)]),
            ["spiele", "sport"]
        );
    }

    #[test]
    fn the_last_twenty_places_are_kept_each_once() {
        let mut memory = state::Memory::default();
        for n in 1..=22 {
            memory.visit(id(n));
        }
        memory.visit(id(10));
        assert_eq!(memory.recent.len(), 20);
        assert_eq!(memory.recent[..3], [id(10), id(22), id(21)]);
        assert_eq!(memory.recent.iter().filter(|r| **r == id(10)).count(), 1);
        assert_eq!(memory.recent.last(), Some(&id(3)));
    }

    /// GEL-196: the first character narrows the results to one kind; alone
    /// it lists the kind as the empty query does.
    #[test]
    fn a_prefix_narrows_to_its_kind() {
        let entries = || {
            let mut all = channels(&[
                "Musikfreunde",
                "musik",
                "neues",
                "spiele",
                "Musikzimmer",
                "Musikverein",
            ]);
            all[0].kind = Kind::Dm;
            all[2].badge.dot = true;
            all[4].kind = Kind::Voice;
            all[5].kind = Kind::Server;
            all.insert(0, mark_read());
            all
        };
        let found = |query: &str| listed(entries(), query, &[id(4), id(3)]);
        assert_eq!(found("#mus"), ["musik"]);
        assert_eq!(found("!mus"), ["Musikzimmer"]);
        assert_eq!(found("*mus"), ["Musikverein"]);
        assert_eq!(found("@mus"), ["Musikfreunde"]);
        assert_eq!(found("mus").len(), 4);
        assert_eq!(found("#"), ["neues", "spiele", "musik"]);
        assert_eq!(found("! "), ["Musikzimmer"]);
        assert!(found("mus#").is_empty());
        assert!(found(" !mus").is_empty());
    }

    /// GEL-119: an invite link leads, a bare code comes after what is named
    /// like it, and another instance's invite opens in the browser.
    #[test]
    fn an_invite_is_offered_beside_what_matches() {
        const CODE: &str = "wartungsraum";
        let labels = |query: &str, names: &[&str]| -> Vec<String> {
            let entries = names.iter().map(|name| entry(name, 0, false)).collect();
            let linked = parse_invite(query, "https://gelabber.example/invite/x");
            results(entries, query, &[], linked)
                .iter()
                .map(|f| found_row(f, &Theme::dark()).label)
                .collect()
        };
        let link = format!("https://gelabber.example/invite/{CODE}");
        // A channel can be named anything, the link included.
        assert_eq!(
            labels(&link, &[&link]),
            ["Einladung öffnen".to_owned(), format!("#{link}")]
        );
        assert_eq!(
            labels(CODE, &[CODE, "allgemein"]),
            ["#wartungsraum", "Einladung öffnen"]
        );
        assert_eq!(labels(CODE, &["allgemein"]), ["Einladung öffnen"]);
        assert_eq!(
            labels(
                &format!("https://other.example/invite/{CODE}"),
                &["allgemein"]
            ),
            ["other.example im Browser öffnen"]
        );
        assert!(labels("https://other.example/", &["allgemein"]).is_empty());
        assert_eq!(labels("allg", &["allgemein"]), ["#allgemein"]);
        assert_eq!(labels("", &["allgemein"]), ["#allgemein"]);
    }

    /// A voice channel's entry shows what is unread in its chat (GEL-211),
    /// as its row in the channel list does.
    #[test]
    fn a_voice_channel_shows_its_chats_unread() {
        let theme = Theme::dark();
        for badge in [
            Badge {
                count: 0,
                dot: true,
            },
            Badge {
                count: 2,
                dot: true,
            },
        ] {
            let voice = Entry {
                kind: Kind::Voice,
                ..entry("wohnzimmer", badge.count, badge.dot)
            };
            let row = row_of(&voice, &theme);
            assert_eq!((row.badge.count, row.badge.dot), (badge.count, badge.dot));
        }
    }

    /// GEL-196: "Springen zu …" in the header of the channel list and of the
    /// direct messages opens the switcher, and Enter there leads back to the
    /// place opened before the current one.
    #[test]
    fn the_sidebars_open_the_switcher_which_leads_back() {
        use egui::Key;
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable as _;

        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, click_role, launcher, wait_for_label, wait_for_path,
            workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
        let _config = TempConfig::new("switcher-recent");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let first = format!("/s/{HOME}/c/{MUSIK}");
        let mut h = launcher(&api, &first);
        wait_for_label(&mut h, "spiele");
        let open = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, path: &str| {
            h.state_mut().app().expect("the app").navigate(path);
            wait_for_path(h, path);
            h.run_steps(2);
        };
        open(&mut h, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        // An overview is no visit.
        open(&mut h, &format!("/s/{HOME}"));
        open(&mut h, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        click_role(&mut h, Role::Button, shell::switcher_open());
        wait_for_label(&mut h, shell::switcher_title());
        h.key_press(Key::Enter);
        wait_for_path(&mut h, &first);

        open(&mut h, "/d");
        assert!(h.query_by_label(shell::switcher_title()).is_none());
        click_role(&mut h, Role::Button, shell::switcher_open());
        wait_for_label(&mut h, shell::switcher_title());
        h.key_press(Key::Enter);
        wait_for_path(&mut h, &first);
    }

    /// The server whose overview is open is no place to switch to.
    #[test]
    fn the_open_overview_is_left_out() {
        use crate::app::testkit::{HOME, workspace};
        let listed = workspace("GET", "/servers").expect("the servers").body;
        let mut s = gelabber_client::State::default();
        s.servers
            .push(serde_json::from_value(listed[0].clone()).expect("a server"));
        let server: Uuid = HOME.parse().expect("an id");
        let now = chrono::Utc::now();
        assert_eq!(entries_of(&s, None, now).0.len(), 1);
        assert!(entries_of(&s, Some(server), now).0.is_empty());
    }
}
