//! The quick switcher (components/QuickSwitcher.tsx, quickSwitch.ts):
//! every server, channel and DM by typing part of its name, unread first,
//! then "Alles als gelesen markieren" (GEL-225) and the places opened last
//! (GEL-196), and, once something is typed, the people without a DM and the
//! settings (GEL-200).

use egui::Ui;
use gelabber_client::{Badge, ChannelKind, OpState, PresenceStatus};
use gelabber_i18n::{friends, servers, settings, settings_search, shell};
use uuid::Uuid;

use super::picker::{self, PickerState, Row, RowIcon};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::initials::{tile_initials, tile_tone};
use crate::route::Route;
use crate::screens::settings::search;
use crate::screens::shell::dialogs::{ForeignInvite, InviteError, Linked, read_link};
use crate::screens::shell::people::{self, Candidate};
use crate::screens::shell::{channel_sidebar, common, state};
use crate::theme::Theme;
use crate::widgets::{Modal, ModalWidth};

pub struct Switcher {
    picker: PickerState,
    /// Server details were asked for once.
    loading: bool,
    /// The person picked: it stays open until their DM is there.
    waiting: Option<Uuid>,
}

impl Default for Switcher {
    fn default() -> Self {
        Self {
            picker: PickerState::default(),
            loading: false,
            waiting: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Server,
    Text,
    Voice,
    Forum,
    Media,
    /// A followed post of a forum (GEL-272).
    Post,
    Dm,
    /// Someone without a listed DM.
    Person,
    Setting,
    Action,
}

/// The characters of [`Kind::of_prefix`] as the field shows them.
fn filters() -> [picker::Filter; 4] {
    [
        ('#', shell::switcher_only_channels()),
        ('!', shell::switcher_only_voice()),
        ('*', shell::switcher_only_servers()),
        ('@', shell::switcher_only_people()),
    ]
}

impl Kind {
    /// What a query's first character narrows the switcher to.
    fn of_prefix(prefix: char) -> Option<&'static [Self]> {
        match prefix {
            '#' => Some(&[Self::Text, Self::Forum, Self::Media, Self::Post]),
            '!' => Some(&[Self::Voice]),
            '*' => Some(&[Self::Server]),
            '@' => Some(&[Self::Dm, Self::Person]),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Target {
    Server(Uuid),
    Channel(Uuid, Uuid),
    Dm(Uuid),
    /// Their DM opens or starts.
    Person(Uuid),
    /// Its address.
    Setting(String),
    /// "Alles als gelesen markieren" (GEL-225).
    MarkEverythingRead,
}

impl Target {
    /// The channel or DM it opens.
    pub(crate) fn conversation(&self) -> Option<Uuid> {
        match self {
            Self::Channel(_, id) | Self::Dm(id) => Some(*id),
            Self::Server(_) | Self::Person(_) | Self::Setting(_) | Self::MarkEverythingRead => None,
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
    /// The person or a DM's other person, whose tint the initials sit on.
    person: Option<Uuid>,
    /// Theirs: the presence the DM list shows (GEL-164).
    presence: Option<PresenceStatus>,
    /// Someone's other names, which find them too: the account's where
    /// `label` is the viewer's nickname (GEL-313), the username, their
    /// nicknames in servers (GEL-91).
    aliases: Vec<String>,
    /// Words that find a setting, separated by commas.
    keywords: String,
}

impl Entry {
    fn new(kind: Kind, label: impl Into<String>, target: Target) -> Self {
        Self {
            kind,
            label: label.into(),
            detail: None,
            target,
            badge: Badge::default(),
            avatar: None,
            person: None,
            presence: None,
            aliases: Vec::new(),
            keywords: String::new(),
        }
    }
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
        let label = shell::mark_everything_read();
        let action = Entry::new(Kind::Action, label, Target::MarkEverythingRead);
        entries.insert(0, action);
    }
    (entries, missing)
}

/// DMs, then per server its channels, its followed posts and the server; the
/// conversation or server overview open now is left out, a conversation also
/// from its server's badge. Also the servers whose details are missing.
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
            detail: Some(shell::switcher_dm_detail().into()),
            badge: s.channel_badge(id, now),
            avatar,
            person: dm.map(|dm| dm.peer.id),
            presence: dm
                .filter(|dm| !dm.peer.deleted)
                .map(|dm| s.presence_of(id, dm.peer.id)),
            aliases: dm
                .map(|dm| dm.peer.shown_name().to_owned())
                .into_iter()
                .collect(),
            ..Entry::new(Kind::Dm, label, Target::Dm(id))
        });
    }
    let posts = s.followed_posts();
    let mut missing = Vec::new();
    for server in &s.servers {
        let mut total = Badge::default();
        match s.detail(server.id) {
            Some(detail) => {
                for id in channel_sidebar::channel_order(detail) {
                    if Some(id) == current {
                        continue;
                    }
                    let Some(ch) = detail.channels.iter().find(|c| c.id == id) else {
                        continue;
                    };
                    let badge = s.channel_badge(id, now);
                    total = total + badge;
                    let kind = match ch.kind {
                        ChannelKind::Voice => Kind::Voice,
                        ChannelKind::Forum => Kind::Forum,
                        ChannelKind::Media => Kind::Media,
                        _ => Kind::Text,
                    };
                    // Often named like the server, or like a DM's person.
                    let detail = match kind {
                        Kind::Voice => shell::switcher_voice_detail(&server.name),
                        _ => server.name.clone(),
                    };
                    out.push(Entry {
                        detail: Some(detail),
                        badge,
                        ..Entry::new(kind, ch.name(), Target::Channel(server.id, id))
                    });
                }
            }
            None => missing.push(server.id),
        }
        for (id, post) in posts.iter().filter(|(_, post)| post.server == server.id) {
            if Some(*id) == current {
                continue;
            }
            let forum = s.forum(post.forum).map(|forum| forum.name().to_owned());
            let title = match &forum {
                Some(forum) if post.title.is_empty() => forum.clone(),
                _ => post.title.clone(),
            };
            out.push(Entry {
                detail: forum.or_else(|| Some(server.name.clone())),
                badge: s.channel_badge(*id, now),
                ..Entry::new(Kind::Post, title, Target::Channel(server.id, *id))
            });
        }
        if Some(server.id) == current {
            continue;
        }
        out.push(Entry {
            detail: Some(shell::switcher_server_detail().into()),
            badge: total,
            avatar: server.icon_url.clone(),
            ..Entry::new(
                Kind::Server,
                server.name.as_str(),
                Target::Server(server.id),
            )
        });
    }
    (out, missing)
}

/// Adds `people` to `entries`: their other names to those with a listed DM,
/// and an entry for each of the others (`personEntries`), friends first,
/// then by name. Whom the user blocks is left out; the server does not say
/// who blocks the user (#619).
fn add_people(s: &gelabber_client::State, entries: &mut Vec<Entry>, people: Vec<Candidate>) {
    for person in people {
        if person.dm.is_some() {
            let dm = entries.iter_mut().find(|e| e.person == Some(person.id));
            dm.into_iter()
                .for_each(|dm| dm.aliases.extend_from_slice(&person.other_names));
        } else if !s.blocks_user(person.id) {
            entries.push(person_entry(s, person));
        }
    }
}

fn person_entry(s: &gelabber_client::State, person: Candidate) -> Entry {
    let detail = if person.friend {
        Some(friends::new_message_friend().to_owned())
    } else {
        person.servers.first().cloned()
    };
    let label = s.display_name(person.id, &person.name).to_owned();
    let mut aliases = person.other_names;
    aliases.push(person.name);
    // Where a server is shared its live presence counts, else what the
    // friend list says.
    let live = s.presence.values().find_map(|map| map.get(&person.id));
    let listed = || {
        let friend = s.friends.iter().flat_map(|f| &f.friends);
        let mut friend = friend.filter(|f| person.servers.is_empty() && f.user.id == person.id);
        friend.next()?.status
    };
    let presence = live.copied().or_else(listed);
    Entry {
        detail,
        avatar: person.avatar,
        person: Some(person.id),
        presence: Some(presence.unwrap_or(PresenceStatus::Offline)),
        aliases,
        ..Entry::new(Kind::Person, label, Target::Person(person.id))
    }
}

/// `settingEntries`.
fn setting_entry(found: search::Found) -> Entry {
    Entry {
        detail: Some(match found.page {
            Some(page) => settings_search::detail(page),
            None => settings::title().to_owned(),
        }),
        aliases: found.names.map(str::to_owned).into(),
        keywords: found.keywords.join(", "),
        ..Entry::new(Kind::Setting, found.label, Target::Setting(found.href))
    }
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

/// `entryScore`: by the name, a person also by their other names and a
/// setting by the other language's. A setting takes no letters with gaps,
/// which some word nearly always has; the start of one of its keywords
/// counts as the start of a word.
fn score(entry: &Entry, query: &str) -> Option<u8> {
    let names = std::iter::once(&entry.label).chain(&entry.aliases);
    let by_name = names
        .filter_map(|name| picker::match_score(query, name))
        .max();
    if entry.kind == Kind::Setting {
        let by_keyword = picker::match_score(query, &entry.keywords);
        let by_keyword = by_keyword.filter(|score| *score >= 3).map(|_| 3);
        return by_name.max(by_keyword).filter(|score| *score >= 2);
    }
    by_name
}

/// Listed at a time.
const SHOWN: usize = 50;

/// `rankEntries`: best match first, unread leading among equals, at most
/// [`SHOWN`].
pub(crate) fn rank(entries: Vec<Entry>, query: &str) -> Vec<Entry> {
    let mut ranked = rank_all(entries, query);
    ranked.truncate(SHOWN);
    ranked
}

fn rank_all(entries: Vec<Entry>, query: &str) -> Vec<Entry> {
    let mut scored: Vec<(u8, usize, Entry)> = entries
        .into_iter()
        .enumerate()
        .filter_map(|(i, e)| score(&e, query).map(|s| (s, i, e)))
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(unread_rank(b.2.badge).cmp(&unread_rank(a.2.badge)))
            .then(b.2.badge.count.cmp(&a.2.badge.count))
            .then(a.1.cmp(&b.1))
    });
    scored.into_iter().map(|(_, _, e)| e).collect()
}

/// Recent places the empty query lists.
const RECENT_SHOWN: usize = 8;

/// The rows a heading stands over, counted from the first.
type Headings = Vec<(usize, &'static str)>;

/// `unsearched`: the entries while nothing is typed. What is unread, the
/// places opened last (`recent`, newest first), the rest as it comes and at
/// the end what is no place: Enter never marks everything read while there
/// is a place to open (GEL-734).
fn unsearched(entries: Vec<Entry>, recent: &[Uuid]) -> (Vec<Entry>, Headings) {
    let (actions, places): (Vec<Entry>, Vec<Entry>) = entries
        .into_iter()
        .partition(|entry| entry.kind == Kind::Action);
    // A server's mark is that of its channels, which stand here themselves.
    let (unread, mut rest): (Vec<Entry>, Vec<Entry>) = places
        .into_iter()
        .partition(|entry| entry.kind != Kind::Server && unread_rank(entry.badge) > 0);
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
    let room = SHOWN - actions.len();
    let mut found = Vec::new();
    let mut headings = Vec::new();
    for (name, part) in [
        (shell::switcher_unread(), rank_all(unread, "")),
        (shell::switcher_recent(), visited),
        (shell::switcher_more(), rest),
    ] {
        let before = found.len();
        found.extend(part.into_iter().take(room - before));
        if found.len() > before {
            headings.push((before, name));
        }
    }
    if !actions.is_empty() {
        headings.push((found.len(), shell::switcher_actions()));
        found.extend(actions);
    }
    // One group needs no name.
    if headings.len() == 1 {
        headings.clear();
    }
    (found, headings)
}

/// People without a DM a word lists; "@" lists more.
const PEOPLE_SHOWN: usize = 10;

/// The entries that match `query`: its first character may narrow them to
/// some kinds ([`Kind::of_prefix`]). People and settings come with a word.
fn places(mut entries: Vec<Entry>, query: &str, recent: &[Uuid]) -> (Vec<Entry>, Headings) {
    let mut rest = query.chars();
    let Some(kinds) = rest.next().and_then(Kind::of_prefix) else {
        if query.trim().is_empty() {
            entries.retain(|entry| !matches!(entry.kind, Kind::Person | Kind::Setting));
            return unsearched(entries, recent);
        }
        let mut people = 0;
        let mut found = rank_all(entries, query);
        found.retain(|entry| {
            people += usize::from(entry.kind == Kind::Person);
            entry.kind != Kind::Person || people <= PEOPLE_SHOWN
        });
        found.truncate(SHOWN);
        return (found, Vec::new());
    };
    entries.retain(|entry| kinds.contains(&entry.kind));
    if rest.as_str().trim().is_empty() {
        unsearched(entries, recent)
    } else {
        (rank(entries, rest.as_str()), Vec::new())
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
) -> (Vec<Found>, Headings) {
    let (places, headings) = places(entries, query, recent);
    let mut found: Vec<Found> = places.into_iter().map(Found::Place).collect();
    match linked {
        Ok(linked) if query.contains('/') => found.insert(0, Found::Linked(linked)),
        Ok(linked) => found.push(Found::Linked(linked)),
        Err(InviteError::Foreign(Some(invite))) => found.insert(0, Found::ForeignInvite(invite)),
        Err(_) => {}
    }
    (found, headings)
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
        trailing: None,
        icon: match (e.kind, &e.target) {
            (Kind::Dm | Kind::Person, _) => RowIcon::Avatar {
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
            (Kind::Forum | Kind::Post, _) => RowIcon::Glyph(Icon::Forum),
            (Kind::Media, _) => RowIcon::Glyph(Icon::Image),
            (Kind::Action, _) => RowIcon::Glyph(Icon::CheckCheck),
            (Kind::Setting, _) => RowIcon::Glyph(Icon::Gear),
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
    if let Some(user) = s.waiting {
        if let Some(dm) = dm_with(app, user) {
            app.nav.navigate(&format!("/d/{dm}"));
            return false;
        }
        // The refusal is a toast; the switcher takes another choice.
        let refused = app
            .client
            .with_state(|s| matches!(s.op("dm"), Some(OpState::Failed(_))));
        if refused {
            s.waiting = None;
        }
    }
    let now = chrono::Utc::now();
    let typed = !s.picker.query.trim().is_empty();
    let ((mut all, missing), user) = app.client.with_state(|s| {
        let (mut all, missing) = entries(s, current, now);
        if typed {
            add_people(s, &mut all, people::candidates(s));
        }
        ((all, missing), s.me().map(|me| me.id))
    });
    if typed {
        all.extend(search::found(&ctx, app).into_iter().map(setting_entry));
    }
    if !s.loading {
        s.loading = true;
        for id in missing {
            app.client.refresh_server(id);
        }
    }
    let linked = read_link(app.client.http(), &s.picker.query);
    let recent = state::memory(&ctx, user).recent;
    let (found, headings) = results(all, &s.picker.query, &recent, linked);
    let theme = Theme::of(&ctx);
    let rows: Vec<Row> = found.iter().map(|f| found_row(f, &theme)).collect();
    let empty = shell::switcher_empty(s.picker.query.trim());
    let mut picked = None;
    let output = Modal::new("quick-switcher", shell::switcher_title())
        .quick()
        .width(ModalWidth::Wide)
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                picked = picker::show_quick(
                    ui,
                    app.images,
                    "quick-switcher",
                    &mut s.picker,
                    shell::switcher_label(),
                    &filters(),
                    &rows,
                    &headings,
                    &empty,
                    s.waiting.is_some(),
                );
            },
            None,
        );
    if let Some(i) = picked {
        match &found[i] {
            Found::Place(Entry {
                target: Target::Person(user),
                ..
            }) => match dm_with(app, *user) {
                Some(dm) => app.nav.navigate(&format!("/d/{dm}")),
                None => {
                    app.client.start_dm(*user);
                    s.waiting = Some(*user);
                    return true;
                }
            },
            Found::Place(entry) => go(ui, app, entry.target.clone()),
            Found::Linked(linked) => app.nav.navigate(&linked.path()),
            Found::ForeignInvite(invite) => crate::platform::open_link(&ctx, &invite.url),
        }
        return false;
    }
    !output.close_requested
}

/// The DM with `user`, or the message request they sent.
fn dm_with(app: &AppCtx, user: Uuid) -> Option<Uuid> {
    app.client.with_state(|s| {
        let request = || s.dm_requests.as_ref()?.iter().find(|d| d.peer.id == user);
        s.dm_with(user).or_else(request).map(|dm| dm.id)
    })
}

fn go(ui: &Ui, app: &mut AppCtx, target: Target) {
    match target {
        // Asked of the server first, in `show`.
        Target::Person(_) => {}
        Target::Setting(href) => search::open(ui.ctx(), app, &href),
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
            badge: Badge { count, dot },
            ..Entry::new(Kind::Text, label, Target::Dm(Uuid::nil()))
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
                "id": dm, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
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
        let (found, _) = places(entries, query, recent);
        found.into_iter().map(|entry| entry.label).collect()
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
        assert_eq!(listed(entries, "", &[id(1)]), ["b", "a", "alles gelesen"]);
    }

    #[test]
    fn recent_places_follow_what_is_unread() {
        let mut entries = channels(&["a", "b", "c", "d"]);
        entries[1].badge.dot = true;
        entries[3].badge.count = 1;
        entries.insert(0, mark_read());
        assert_eq!(
            listed(entries, "", &[id(1), id(2)]),
            ["d", "b", "c", "a", "alles gelesen"]
        );
        // However much is unread, the action stays in the list.
        let mut entries: Vec<Entry> = (0..60).map(|_| entry("neu", 0, true)).collect();
        entries.insert(0, mark_read());
        let found = listed(entries, "", &[]);
        assert_eq!(found.len(), SHOWN);
        assert_eq!(found.last().map(String::as_str), Some("alles gelesen"));
    }

    /// GEL-734: Strg+K and Enter go somewhere, they do not mark everything
    /// read, also when only the open place or muted ones are unread.
    #[test]
    fn a_place_leads_while_something_is_unread() {
        use crate::app::testkit::{ALLGEMEIN, HOME, workspace};
        let get = |path: &str| workspace("GET", path).expect("a reply").body;
        let mut s = gelabber_client::State::default();
        s.servers
            .push(serde_json::from_value(get("/servers")[0].clone()).expect("a server"));
        let detail: gelabber_client::ServerDetail =
            serde_json::from_value(get(&format!("/servers/{HOME}"))).expect("its detail");
        let open: Uuid = ALLGEMEIN.parse().expect("an id");
        let other = detail.channels.iter().find(|c| c.id != open);
        let other = other.expect("a second channel").id;
        s.server_details.insert(detail.server.id, detail);
        let unread = |channel: Uuid, muted: bool| {
            serde_json::from_value(serde_json::json!({
                "channel_id": channel, "server_id": HOME, "unread_count": 1,
                "mention_count": 0, "level": "all", "muted": muted,
                "membership_at": "2026-01-01T00:00:00Z", "suppress_everyone": false, "content_hidden": false
            }))
            .expect("a read state")
        };
        let first = |s: &gelabber_client::State, recent: &[Uuid]| {
            let (entries, _) = entries(s, Some(open), chrono::Utc::now());
            assert!(entries.iter().any(|e| e.kind == Kind::Action));
            places(entries, "", recent).0.remove(0).target
        };
        s.read.insert(open, unread(open, false));
        assert_eq!(first(&s, &[open, other]).conversation(), Some(other));
        assert!(!matches!(first(&s, &[]), Target::MarkEverythingRead));
        s.read.insert(other, unread(other, true));
        assert_eq!(first(&s, &[open, other]).conversation(), Some(other));
        assert!(!matches!(first(&s, &[]), Target::MarkEverythingRead));
        s.read.insert(other, unread(other, false));
        assert_eq!(first(&s, &[]).conversation(), Some(other));
    }

    /// GEL-909: the groups are named where there is more than one, and a
    /// server whose channels are listed does not count as unread itself.
    #[test]
    fn unread_recent_and_the_rest_stand_apart() {
        let entries = || {
            let mut all = channels(&["a", "b", "c", "Wohnzimmer"]);
            all[1].badge.dot = true;
            all[3].kind = Kind::Server;
            all[3].badge.dot = true;
            all.insert(0, mark_read());
            all
        };
        let (found, headings) = places(entries(), "", &[id(2)]);
        let found: Vec<&str> = found.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(found, ["b", "c", "a", "Wohnzimmer", "alles gelesen"]);
        assert_eq!(
            headings,
            [
                (0, "Ungelesen"),
                (1, "Zuletzt besucht"),
                (2, "Weitere"),
                (4, "Aktionen")
            ]
        );
        assert!(places(channels(&["a", "b"]), "", &[]).1.is_empty());
        assert!(places(entries(), "wohn", &[]).1.is_empty());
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
            let (found, _) = results(entries, query, &[], linked);
            found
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
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::K);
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

    /// GEL-200: everyone from the shared servers and the friends, each once
    /// and found by any of their names. A listed DM stands for its person,
    /// and whom the user blocks and the bots, which take no direct message,
    /// are left out.
    #[test]
    fn people_are_found_once_by_each_of_their_names() {
        use crate::app::testkit::{HOME, workspace};
        use serde_json::json;

        let user = |n: usize, name: &str, username: &str| json!({"id": id(n), "name": name, "username": username, "avatar_url": null});
        let mut detail = workspace("GET", &format!("/servers/{HOME}"))
            .expect("the server")
            .body;
        let member = detail["members"][0].clone();
        let member = |n: usize, name: &str, username: &str, nickname: &str| {
            let mut one = member.clone();
            one["user_id"] = json!(id(n));
            one["name"] = json!(name);
            one["username"] = json!(username);
            one["nickname"] = json!(nickname);
            one
        };
        let mut bot = member(9, "Wetterfee", "wetterfee", "Regen");
        bot["bot"] = json!(true);
        detail["members"] = json!([
            member(1, "Anna", "wanderin", "Ann"),
            member(2, "Ben", "bergziege", "Benni"),
            member(3, "Cem", "cem_k", "Cemo"),
            member(4, "Dora", "dorade", "Do"),
            bot,
        ]);
        let mut s = gelabber_client::State::default();
        let server: gelabber_client::ServerDetail =
            serde_json::from_value(detail).expect("a server");
        s.servers.push(server.server.clone());
        s.server_details.insert(server.server.id, server);
        s.friends = Some(
            serde_json::from_value(json!({"friends": [
                {"user": user(1, "Anna", "wanderin"), "since": "2026-01-01T00:00:00Z"},
                {"user": user(5, "Emil", "emil"), "since": "2026-01-01T00:00:00Z",
                 "status": "i"},
            ]}))
            .expect("friends"),
        );
        s.dms.push(
            serde_json::from_value(json!({
                "id": id(20), "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": id(2), "name": "Ben", "avatar_url": null}
            }))
            .expect("a DM"),
        );
        s.blocks = Some(vec![
            serde_json::from_value(
                json!({"id": id(4), "name": "Dora", "created_at": "2026-01-01T00:00:00Z"}),
            )
            .expect("a block"),
        ]);
        s.nicknames.insert(id(3), "Nachbar".into());
        s.apply_presence(
            HOME.parse().unwrap(),
            Some(id(3)),
            Some(PresenceStatus::Dnd),
            None,
        );

        let everyone = || {
            let (mut all, _) = entries_of(&s, None, chrono::Utc::now());
            add_people(&s, &mut all, people::candidates(&s));
            all
        };
        let found = |query: &str| -> Vec<(String, Option<String>)> {
            let (found, _) = places(everyone(), query, &[]);
            found.into_iter().map(|e| (e.label, e.detail)).collect()
        };
        let row = |label: &str, detail: &str| (label.to_owned(), Some(detail.to_owned()));
        let friend = friends::new_message_friend();
        assert_eq!(
            found("@"),
            [
                row("Ben", shell::switcher_dm_detail()),
                row("Anna", friend),
                row("Emil", friend),
                row("Nachbar", "Wohnzimmer"),
            ]
        );
        for name in ["Anna", "wanderin", "Ann"] {
            assert_eq!(found(name)[0], row("Anna", friend), "{name}");
        }
        for name in ["Nachbar", "Cem", "cem_k", "Cemo"] {
            assert_eq!(found(name)[0], row("Nachbar", "Wohnzimmer"), "{name}");
        }
        for name in ["Ben", "bergziege", "Benni"] {
            assert_eq!(found(name), [row("Ben", shell::switcher_dm_detail())]);
        }
        assert!(found("dorade").is_empty());
        assert!(found("wetterfee").is_empty());
        // Nobody before something is typed.
        assert!(found("").iter().all(|(label, _)| label != "Anna"));
        let presence = |label: &str| {
            let all = everyone();
            all.iter().find(|e| e.label == label).unwrap().presence
        };
        assert_eq!(presence("Nachbar"), Some(PresenceStatus::Dnd));
        assert_eq!(presence("Emil"), Some(PresenceStatus::Idle));
        assert_eq!(presence("Anna"), Some(PresenceStatus::Offline));
    }

    #[test]
    fn a_word_lists_ten_people_and_the_prefix_more() {
        let many = || -> Vec<Entry> {
            (0..60)
                .map(|n| Entry::new(Kind::Person, "Kim", Target::Person(id(n))))
                .chain([entry("kimchi", 0, false)])
                .collect()
        };
        let found = listed(many(), "kim", &[]);
        assert_eq!(found.len(), 11);
        assert_eq!(found[10], "kimchi");
        assert_eq!(listed(many(), "@kim", &[]).len(), 50);
    }

    /// GEL-200: settings are found by the words of both languages, whatever
    /// the interface's, and named in the interface's.
    #[test]
    fn settings_are_found_in_both_languages() {
        let first = |query: &str| {
            let all = search::found_in(|_| true, |_| true);
            let all = all.into_iter().map(setting_entry).collect();
            let (found, _) = places(all, query, &[]);
            found
                .into_iter()
                .next()
                .map(|e| (e.label, e.detail.unwrap()))
        };
        let row = |label: &str, detail: &str| Some((label.to_owned(), detail.to_owned()));
        for query in ["Mikrofon", "microphone", "mikro"] {
            assert_eq!(first(query), row("Mikrofon", "Einstellungen › Ton & Video"));
        }
        assert_eq!(
            first("Push-to-Talk"),
            row("Push-to-Talk", "Einstellungen › Tastenkürzel")
        );
        for query in ["Sprechtaste", "voice activity"] {
            assert_eq!(first(query), row("Senden", "Einstellungen › Ton & Video"));
        }
        for query in ["Sprache", "language", "English"] {
            assert_eq!(
                first(query),
                row("Sprache der App", "Einstellungen › App & Hilfe")
            );
        }
        assert_eq!(
            first("dark"),
            row("Farbschema", "Einstellungen › Darstellung")
        );
        assert_eq!(
            first("notifications"),
            row("Benachrichtigungen", "Einstellungen")
        );
        // No setting has a word that starts so, though many have the letters.
        assert_eq!(first("eineu"), None);
        // They come with a word, and none is a person.
        assert_eq!(first(""), None);
        assert_eq!(first("@Mikrofon"), None);

        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            first("Mikrofon"),
            row("Microphone", "Settings › Sound & video")
        );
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
