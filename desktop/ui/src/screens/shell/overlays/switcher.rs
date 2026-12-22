//! The quick switcher (components/QuickSwitcher.tsx, quickSwitch.ts):
//! every server, channel and DM by typing part of its name, unread first,
//! and "Alles als gelesen markieren" (GEL-225); and the shortcut sheet
//! (`ShortcutSheet`, shellShortcuts.ts).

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
use crate::widgets::{Button, Modal};

#[derive(Default)]
pub struct Switcher {
    picker: PickerState,
    /// Server details were asked for once.
    loading: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Server,
    Text,
    Voice,
    Dm,
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Server(Uuid),
    Channel(Uuid, Uuid),
    Dm(Uuid),
}

pub(crate) struct Entry {
    kind: Kind,
    label: String,
    detail: String,
    pub(crate) target: Target,
    pub(crate) badge: Badge,
    avatar: Option<String>,
    /// A DM's other person, whose tint its initials sit on.
    person: Option<Uuid>,
    /// A DM's other person: the presence the DM list shows (GEL-164).
    presence: Option<gelabber_client::PresenceStatus>,
}

/// `switchEntries`: DMs, then per server its channels and the server; the
/// conversation open now is left out.
fn entries(app: &AppCtx, current: Option<Uuid>) -> (Vec<Entry>, Vec<Uuid>) {
    let now = chrono::Utc::now();
    app.client.with_state(|s| entries_of(s, current, now))
}

/// [`entries`] from the client's state; also the servers whose details
/// are missing.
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
            detail: shell::switcher_dm_detail().into(),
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
                        detail: server.name.clone(),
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
        out.push(Entry {
            kind: Kind::Server,
            label: server.name.clone(),
            detail: shell::switcher_server_detail().into(),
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
fn results(entries: Vec<Entry>, query: &str, linked: Result<Linked, InviteError>) -> Vec<Found> {
    let mut found: Vec<Found> = rank(entries, query).into_iter().map(Found::Place).collect();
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
        detail: Some(e.detail.clone()),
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
        Route::Channel(_, c) | Route::Dm(c) => Some(*c),
        _ => None,
    };
    let (all, missing) = entries(app, current);
    if !s.loading {
        s.loading = true;
        for id in missing {
            app.client.refresh_server(id);
        }
    }
    let linked = read_link(app.client.http(), &s.picker.query);
    let found = results(all, &s.picker.query, linked);
    let theme = Theme::of(&ctx);
    let rows: Vec<Row> = found.iter().map(|f| found_row(f, &theme)).collect();
    let empty = shell::switcher_empty(s.picker.query.trim());
    let unread = app.client.with_state(super::notify::anything_unread);
    let mut picked = None;
    let mut everything = false;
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
            let button = || {
                Button::new(shell::mark_everything_read())
                    .small()
                    .ghost()
                    .disabled(!unread)
            };
            let (hint, muted) = (shell::switcher_hint(), theme.c.muted);
            let beside = text::Block::single(ui, hint, text::META, muted).width()
                + 12.0
                + button().natural_width(ui);
            if beside <= ui.available_width() {
                ui.horizontal(|ui| {
                    text::label(ui, hint, text::META, muted);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        everything = ui.add(button()).clicked();
                    });
                });
            } else {
                // A narrow window: the button under the hint, not over it.
                text::label(ui, hint, text::META, muted);
                ui.add_space(8.0);
                everything = ui.add(button()).clicked();
            }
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
    if everything {
        super::notify::mark_everything_read(app.client);
        return false;
    }
    !output.close_requested
}

fn go(ui: &Ui, app: &mut AppCtx, target: Target) {
    match target {
        Target::Dm(c) => app.nav.navigate(&format!("/d/{c}")),
        Target::Channel(s, c) => app.nav.navigate(&format!("/s/{s}/c/{c}")),
        Target::Server(server) => open_server(ui.ctx(), app, server),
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
            detail: String::new(),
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

    /// GEL-119: an invite link leads, a bare code comes after what is named
    /// like it, and another instance's invite opens in the browser.
    #[test]
    fn an_invite_is_offered_beside_what_matches() {
        const CODE: &str = "wartungsraum";
        let labels = |query: &str, names: &[&str]| -> Vec<String> {
            let entries = names.iter().map(|name| entry(name, 0, false)).collect();
            let linked = parse_invite(query, "https://gelabber.example/invite/x");
            results(entries, query, linked)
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
}
