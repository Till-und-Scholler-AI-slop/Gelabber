//! The quick switcher (components/QuickSwitcher.tsx, quickSwitch.ts):
//! every server, channel and DM by typing part of its name, unread first,
//! and "Alles als gelesen markieren" (GEL-225); and the shortcut sheet
//! (`ShortcutSheet`, shellShortcuts.ts).

use egui::{Rect, Stroke, StrokeKind, Ui, Vec2, pos2};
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
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Button, Modal, hairline_h};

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

/// One shortcut: its keys and what they do.
pub type Shortcut = (Vec<String>, &'static str);

/// `shortcutGroups` with the key names of a non-Mac keyboard: the
/// workspace's keys, with the desktop app's Strg+Umschalt+S and text size
/// keys, the call's
/// (`call_bar::shortcuts`, `kino_key`, the large view's M and Leertaste),
/// then the message list's (`chat::list_keys`). The call's actions show
/// the keys they have (GEL-256), none where there are none; push-to-talk's
/// only while `ptt_on`.
pub fn shortcut_groups(
    keys_of: &crate::shortcuts::Shortcuts,
    ptt_on: bool,
) -> Vec<(&'static str, Vec<Shortcut>)> {
    use crate::shortcuts::CallAction;
    let keys = |k: &[&str]| k.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    let (ctrl, alt, shift) = (shell::keys_ctrl(), shell::keys_alt(), shell::keys_shift());
    let delete = format!("{} / {}", shell::keys_delete(), shell::keys_backspace());
    let mut voice: Vec<Shortcut> = CallAction::ALL
        .into_iter()
        .filter(|a| *a != CallAction::PushToTalk || ptt_on)
        .filter_map(|a| {
            let what = match a {
                CallAction::PushToTalk => shell::shortcuts_push_to_talk(),
                CallAction::Mute => shell::shortcuts_mute(),
                CallAction::Deafen => shell::shortcuts_deafen(),
                CallAction::Camera => shell::shortcuts_camera(),
                CallAction::Live => shell::shortcuts_live(),
                CallAction::Leave => shell::shortcuts_leave(),
                CallAction::VoiceInput => shell::shortcuts_voice_input(),
            };
            Some((keys_of.effective(a)?.parts(), what))
        })
        .collect();
    voice.push((keys(&["K"]), shell::shortcuts_cinema()));
    voice.push((keys(&["C"]), shell::shortcuts_voice_chat()));
    voice.push((
        keys(&[shell::shortcuts_fullscreen_mute_keys()]),
        shell::shortcuts_fullscreen_mute(),
    ));
    vec![
        (
            shell::shortcuts_general(),
            vec![
                (keys(&[ctrl, "K"]), shell::shortcuts_switcher()),
                (keys(&[ctrl, "I"]), shell::shortcuts_inbox()),
                (keys(&[ctrl, "F"]), shell::shortcuts_search()),
                (keys(&[ctrl, shift, "F"]), shell::shortcuts_search_wide()),
                (keys(&[ctrl, alt, "S"]), shell::shortcuts_channel_list()),
                (keys(&[alt, "↑ / ↓"]), shell::shortcuts_channel()),
                (
                    keys(&[alt, shift, "↑ / ↓"]),
                    shell::shortcuts_unread_channel(),
                ),
                (
                    keys(&[ctrl, alt, shift, "↑ / ↓"]),
                    shell::shortcuts_mention_channel(),
                ),
                (keys(&[ctrl, alt, "↑ / ↓"]), shell::shortcuts_server()),
                // On a focused tile of the rail (rail/order.rs, GEL-189).
                (
                    keys(&[ctrl, shift, "↑ / ↓"]),
                    shell::shortcuts_move_server(),
                ),
                // Whatever is open takes Esc first (chat `overlay_open`).
                (keys(&["Esc"]), shell::shortcuts_escape()),
                (keys(&[shift, "Esc"]), shell::shortcuts_server_read()),
                // The desktop app's own (setup.rs), as "Instanz wechseln …".
                (keys(&[ctrl, shift, "S"]), shell::shortcuts_switch_server()),
                // The desktop app's text size (settings `text_size`, GEL-259).
                (keys(&[ctrl, "+"]), shell::shortcuts_text_larger()),
                (keys(&[ctrl, "-"]), shell::shortcuts_text_smaller()),
                (keys(&[ctrl, "0"]), shell::shortcuts_text_normal()),
                (keys(&[ctrl, "/"]), shell::shortcuts_help()),
            ],
        ),
        (shell::shortcuts_voice(), voice),
        // The message fields' (chat `format_bar`, GEL-333).
        (
            shell::shortcuts_writing(),
            vec![
                (keys(&[ctrl, "B"]), shell::shortcuts_bold()),
                (keys(&[ctrl, "I"]), shell::shortcuts_italic()),
                (keys(&[ctrl, "U"]), shell::shortcuts_underline()),
            ],
        ),
        (
            shell::shortcuts_messages(),
            vec![
                (keys(&["↑ / ↓"]), shell::shortcuts_message()),
                (
                    vec![format!(
                        "{} / {}",
                        shell::keys_page_up(),
                        shell::keys_page_down()
                    )],
                    shell::shortcuts_message_page(),
                ),
                (
                    vec![format!("{} / {}", shell::keys_home(), shell::keys_end())],
                    shell::shortcuts_message_ends(),
                ),
                (keys(&["R"]), shell::shortcuts_message_reply()),
                (keys(&["E"]), shell::shortcuts_message_edit()),
                (keys(&["+"]), shell::shortcuts_message_react()),
                (keys(&["C"]), shell::shortcuts_message_copy()),
                (keys(&[&delete]), shell::shortcuts_message_delete()),
                (
                    keys(&[shift, &delete]),
                    shell::shortcuts_message_delete_now(),
                ),
                (keys(&[shift, "F10"]), shell::shortcuts_message_menu()),
                (
                    vec![format!("Tab / → / {}", shell::keys_enter())], // i18n-ok
                    shell::shortcuts_message_controls(),
                ),
                (keys(&["← / Esc"]), shell::shortcuts_message_back()),
                (keys(&["Esc"]), shell::shortcuts_messages_leave()),
                // The conversation's own (chat `conversation_key`, GEL-213).
                (
                    keys(&[shift, shell::keys_page_up()]),
                    shell::shortcuts_first_unread(),
                ),
                (
                    keys(&[shift, shell::keys_page_down()]),
                    shell::shortcuts_latest(),
                ),
                (keys(&[ctrl, shell::keys_end()]), shell::shortcuts_latest()),
            ],
        ),
    ]
}

const KBD: TextStyle = TextStyle::new(12.0, 600.0, 1.4);

/// "Tastenkürzel": each group under its caps heading (`.shortcut-group-title`,
/// gap 20 between groups), description left, keys right, a hairline
/// between rows.
pub fn shortcut_sheet(ui: &mut Ui) -> bool {
    let ctx = ui.ctx().clone();
    let p = crate::screens::settings::prefs::get(&ctx);
    let groups = shortcut_groups(&p.shortcuts, p.voice_input == "ptt");
    let output = Modal::new("shortcuts", shell::shortcuts_title()).show(
        &ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            let width = ui.available_width();
            for (g, (title, shortcuts)) in groups.iter().enumerate() {
                if g > 0 {
                    ui.add_space(20.0);
                }
                let heading = Block::single(ui, &title.to_uppercase(), text::CAPS, c.muted);
                let (head, response) = ui.allocate_exact_size(
                    Vec2::new(width, heading.height() + 2.0),
                    egui::Sense::hover(),
                );
                heading.paint(ui.painter(), head.min);
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, *title));
                for (i, (keys, label)) in shortcuts.iter().enumerate() {
                    // The keys first: the description gets what is left.
                    let blocks: Vec<Block> = keys
                        .iter()
                        .map(|k| Block::single(ui, k, KBD, c.text))
                        .collect();
                    let kbd_w: Vec<f32> = blocks
                        .iter()
                        .map(|b| (b.width() + 16.0).max(26.0))
                        .collect();
                    let keys_w = kbd_w.iter().sum::<f32>() + 4.0 * (blocks.len() - 1) as f32;
                    let desc = Block::wrapped(ui, label, text::UI, c.text, width - keys_w - 16.0);
                    let kbd_h = KBD.line_px() + 4.0 + 3.0;
                    let h = 20.0 + desc.height().max(kbd_h);
                    let last = i + 1 == shortcuts.len();
                    let (row, _) = ui.allocate_exact_size(
                        Vec2::new(width, h + if last { 0.0 } else { 1.0 }),
                        egui::Sense::hover(),
                    );
                    let mid = row.top() + h / 2.0;
                    let painter = ui.painter();
                    desc.paint(painter, pos2(row.left(), mid - desc.height() / 2.0));
                    let mut x = row.right() - keys_w;
                    for (b, w) in blocks.iter().zip(&kbd_w) {
                        let r =
                            Rect::from_min_size(pos2(x, mid - kbd_h / 2.0), Vec2::new(*w, kbd_h));
                        let r = crate::widgets::snap(ui.ctx(), r);
                        painter.rect(
                            r,
                            corner(theme.radius.xs),
                            c.border_strong,
                            Stroke::NONE,
                            StrokeKind::Inside,
                        );
                        // 1px sides and top, a 2px bottom edge.
                        let face = Rect::from_min_max(
                            r.min + Vec2::splat(1.0),
                            r.max - Vec2::new(1.0, 2.0),
                        );
                        painter.rect_filled(face, corner(theme.radius.xs - 1.0), c.surface);
                        b.paint(painter, pos2(r.center().x - b.width() / 2.0, r.top() + 3.0));
                        x += w + 4.0;
                    }
                    if !last {
                        hairline_h(
                            painter,
                            &theme,
                            row.left()..=row.right(),
                            row.bottom() - 1.0,
                        );
                    }
                }
            }
        },
        None,
    );
    !output.close_requested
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

    /// The sheet lists what the keys do: the call's in their own group,
    /// push-to-talk only with a key, as `shortcutGroups` on the web.
    #[test]
    fn the_sheet_groups_the_call_keys() {
        use crate::shortcuts::{Binding, CallAction, Shortcuts, default_shortcut};
        type Keys = crate::shortcuts::Shortcut;
        let defaults = Shortcuts::default();
        let groups = shortcut_groups(&defaults, false);
        let titles: Vec<&str> = groups.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            [
                "Allgemein",
                "Im Sprachkanal",
                "Beim Schreiben",
                "In der Nachrichtenliste"
            ]
        );
        let voice: Vec<String> = groups[1].1.iter().map(|(k, _)| k.join("+")).collect();
        // Strg+Umschalt+M, D and L (⌘ for Strg on a Mac).
        let default = |a| default_shortcut(a).unwrap().text();
        assert_eq!(
            voice,
            [
                default(CallAction::Mute),
                default(CallAction::Deafen),
                default(CallAction::Live),
                "K".into(),
                "C".into(),
                "M / Leertaste".into()
            ]
        );
        if !cfg!(target_os = "macos") {
            assert_eq!(voice[0], "Strg+Umschalt+M");
        }
        assert!(
            groups[0]
                .1
                .iter()
                .any(|(k, _)| k.join("+") == "Strg+Umschalt+S")
        );
        // GEL-221: the inbox right after the switcher.
        let first: Vec<String> = groups[0]
            .1
            .iter()
            .take(2)
            .map(|(k, _)| k.join("+"))
            .collect();
        assert_eq!(first, ["Strg+K", "Strg+I"]);
        assert_eq!(groups[0].1[1].1, "Posteingang öffnen");
        // GEL-213: the mention step right after the unread one.
        let general: Vec<(String, &str)> =
            groups[0].1.iter().map(|(k, l)| (k.join("+"), *l)).collect();
        let unread = general
            .iter()
            .position(|(k, _)| k == "Alt+Umschalt+↑ / ↓")
            .expect("the unread step");
        assert_eq!(
            general[unread + 1],
            (
                "Strg+Alt+Umschalt+↑ / ↓".to_owned(),
                "Vorheriger oder nächster Kanal mit Erwähnung"
            )
        );
        // GEL-259: the text size's keys, the desktop app's own.
        let at = general
            .iter()
            .position(|(k, _)| k == "Strg++")
            .expect("the text size");
        assert_eq!(
            general[at..at + 3],
            [
                ("Strg++".to_owned(), "Text größer"),
                ("Strg+-".to_owned(), "Text kleiner"),
                ("Strg+0".to_owned(), "Text in normaler Größe (100 %)"),
            ]
        );
        // GEL-256: the keys the user assigned, none for a cleared one.
        let mut keys = Shortcuts::default();
        keys.assign(CallAction::PushToTalk, Keys::new(Binding::key("KeyF"), "F"));
        keys.assign(
            CallAction::Camera,
            Keys::new(Binding::parse("Alt+F13").unwrap(), "F13"),
        );
        keys.clear(CallAction::Deafen);
        let rows = |groups: &[(&str, Vec<super::Shortcut>)]| -> Vec<(String, &'static str)> {
            groups[1]
                .1
                .iter()
                .take(4)
                .map(|(k, l)| (k.join("+"), *l))
                .collect()
        };
        assert_eq!(
            rows(&shortcut_groups(&keys, true)),
            [
                ("F".into(), "Zum Sprechen gedrückt halten"),
                (default(CallAction::Mute), "Stummschaltung ein oder aus"),
                ("Alt+F13".into(), "Kamera ein oder aus"),
                (default(CallAction::Live), "Live gehen oder Live beenden"),
            ]
        );
        // Push-to-talk's key only while it is the voice input.
        assert_eq!(
            rows(&shortcut_groups(&keys, false))[0],
            (default(CallAction::Mute), "Stummschaltung ein oder aus")
        );
    }

    /// The message list's keys have their group, last, with the web's
    /// words in both languages (`shortcutGroups`, GEL-438).
    #[test]
    fn the_sheet_lists_the_message_list_keys() {
        let group = |groups: Vec<(&'static str, Vec<Shortcut>)>| {
            let (title, shortcuts) = groups.last().expect("a group").clone();
            let rows: Vec<(String, &str)> = shortcuts
                .into_iter()
                .map(|(keys, label)| (keys.join("+"), label))
                .collect();
            (title, rows)
        };
        assert_eq!(
            group(shortcut_groups(&Default::default(), false)),
            (
                "In der Nachrichtenliste",
                vec![
                    ("↑ / ↓".into(), "Vorherige oder nächste Nachricht"),
                    (
                        "Bild ↑ / Bild ↓".into(),
                        "Einen Bildschirm nach oben oder unten"
                    ),
                    ("Pos1 / Ende".into(), "Erste oder letzte geladene Nachricht"),
                    ("R".into(), "Antworten"),
                    ("E".into(), "Eigene Nachricht bearbeiten"),
                    ("+".into(), "Reaktion auswählen"),
                    ("C".into(), "Text kopieren"),
                    ("Entf / Rücktaste".into(), "Nachricht löschen"),
                    (
                        "Umschalt+Entf / Rücktaste".into(),
                        "Nachricht ohne Nachfrage löschen"
                    ),
                    ("Umschalt+F10".into(), "Menü der Nachricht öffnen"),
                    (
                        "Tab / → / Eingabe".into(),
                        "Zu Links, Reaktionen und Aktionen der Nachricht"
                    ),
                    ("← / Esc".into(), "Zurück zur Nachricht"),
                    ("Esc".into(), "Von der Nachricht zum Eingabefeld"),
                    ("Umschalt+Bild ↑".into(), "Zur ersten ungelesenen Nachricht"),
                    ("Umschalt+Bild ↓".into(), "Zur neuesten Nachricht"),
                    ("Strg+Ende".into(), "Zur neuesten Nachricht"),
                ]
            )
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            group(shortcut_groups(&Default::default(), false)),
            (
                "In the message list",
                vec![
                    ("↑ / ↓".into(), "Previous or next message"),
                    ("Page Up / Page Down".into(), "One screen up or down"),
                    ("Home / End".into(), "First or last loaded message"),
                    ("R".into(), "Reply"),
                    ("E".into(), "Edit your own message"),
                    ("+".into(), "Pick a reaction"),
                    ("C".into(), "Copy the text"),
                    ("Delete / Backspace".into(), "Delete the message"),
                    (
                        "Shift+Delete / Backspace".into(),
                        "Delete the message without asking"
                    ),
                    ("Shift+F10".into(), "Open the message's menu"),
                    (
                        "Tab / → / Enter".into(),
                        "To the message's links, reactions and actions"
                    ),
                    ("← / Esc".into(), "Back to the message"),
                    ("Esc".into(), "From the message to the message field"),
                    ("Shift+Page Up".into(), "Jump to the first unread message"),
                    ("Shift+Page Down".into(), "Jump to the newest message"),
                    ("Ctrl+End".into(), "Jump to the newest message"),
                ]
            )
        );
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
