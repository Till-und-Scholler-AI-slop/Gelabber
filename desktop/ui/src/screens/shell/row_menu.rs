//! The menu of a channel, category, server or conversation (web
//! RowMenu.tsx, rowMenuEntries.ts): a right click, Umschalt+F10 or the
//! context-menu key on the row, or its "…" button. "Als gelesen
//! markieren", "Stummschalten" (a submenu of lengths, or "Stummschaltung
//! aufheben"), "Benachrichtigen bei" (the levels as radio entries, the one
//! that holds named under it) and "Benachrichtigungseinstellungen…"; once
//! saved, a change there says so in a toast with "Rückgängig". The DM
//! button's adds "Alles als gelesen markieren" (GEL-225). A channel and a
//! category (GEL-171) add their entries for those who manage channels, a
//! channel "Kanal anheften" or "Lösen" for everyone (GEL-182), a
//! server "Leute einladen", "Nach oben" and "Nach unten" on the rail
//! (GEL-189), "Zu Ordner hinzufügen…" and "Aus Ordner entfernen" (GEL-192)
//! and "Server verlassen". A folder on the rail has one with its moves, its
//! name and colour and "Ordner auflösen". A voice
//! channel's menu starts with "Beitreten" for who may join it, and "Kanal
//! öffnen" for everyone; then "Kanalstatus festlegen" and "Kanalstatus
//! entfernen" for who may (GEL-162).
//! Someone live in a voice channel has one with "Zuschauen" and their
//! profile (GEL-234). A conversation's adds "Anheften" or "Lösen" and
//! "Unterhaltung schließen" (GEL-282).
//! ↑/↓/Pos1/Ende walk a menu, → and ← open and close a submenu, Esc closes
//! the submenu first, then the menu, and focus goes back to the row.

use std::sync::Arc;

use egui::{Id, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::rank::Direction;
use gelabber_client::{
    Category, Channel, ChannelKind, ListRow, Notice, NotificationLevel, NotificationSetting,
    RailItem, RoleColor, SettingScope, Undo,
};
use gelabber_i18n::{dms, notifications, shell, voice};
use uuid::Uuid;

use super::call_status;
use super::common::{self, paint_mid};
use super::overlays::notify::{MutedAbove, muted_above};
use super::overlays::shortcut_sheet::{self, Row};
use super::overlays::{self, Target, notify};
use super::person_menu::{self, Person, Surface};
use super::personal_list::{Personal, PinMove};
use super::{rail, state};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::chat::forum::menu::{self as post_menu, PostAct};
use crate::screens::server_settings::roles::{self, color_name};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Popover, hairline_h, popover};

/// Whose menu it is (state::RowMenu holds it with the anchor).
#[derive(Clone, Debug)]
pub enum Owner {
    Channel(Uuid, Channel),
    Category(Uuid, Category),
    Server(Uuid, String),
    /// A folder of servers on the rail (GEL-192).
    RailFolder(Uuid, String),
    Dm(Uuid, String),
    /// An unread DM's avatar on the rail: a DM's menu, but not its row's
    /// (that row does not light up with it).
    RailDm(Uuid, String),
    /// The rail's home tile: every conversation.
    AllDms,
    /// Someone live in a voice channel of the channel list.
    Live {
        server: Uuid,
        channel: Uuid,
        user: Uuid,
        name: String,
    },
    /// A server in Entdecken: its id, name and whether the caller's
    /// request to join is pending.
    Listing(Uuid, String, bool),
    /// Someone (GEL-313): the person menu.
    Person(Box<Person>),
    /// An open post (GEL-272).
    Post(Uuid),
}

impl Owner {
    /// The row it belongs to, to keep its "…" in sight while it is open.
    fn key(&self) -> Uuid {
        match self {
            Owner::Channel(_, ch) => ch.id,
            Owner::Category(_, cat) => cat.id,
            Owner::Server(id, _)
            | Owner::RailFolder(id, _)
            | Owner::Dm(id, _)
            | Owner::RailDm(id, _) => *id,
            Owner::AllDms => Uuid::nil(),
            Owner::Live { user, .. } => *user,
            Owner::Listing(id, ..) | Owner::Post(id) => *id,
            Owner::Person(p) => p.user,
        }
    }

    /// Its notification target, if it has notifications.
    fn target(&self) -> Option<Target> {
        match self {
            Owner::Channel(server, ch) => Some(Target::of_channel(*server, ch)),
            Owner::Category(server, cat) => {
                Some(Target::category(cat.id, *server, cat.name().to_owned()))
            }
            Owner::Server(id, name) => Some(Target::server(*id, name)),
            Owner::Dm(id, name) | Owner::RailDm(id, name) => Some(Target::dm(*id, name.clone())),
            Owner::AllDms => Some(Target::all_dms()),
            Owner::RailFolder(..)
            | Owner::Live { .. }
            | Owner::Listing(..)
            | Owner::Person(_)
            | Owner::Post(_) => None,
        }
    }

    /// The menu's name (`aria-label`).
    fn label(&self) -> String {
        match self {
            Owner::Channel(_, ch) => common::channel_tag(ch.kind, ch.name()),
            Owner::Category(_, cat) => shell::row_menu_category_label(cat.name()),
            Owner::Server(_, name)
            | Owner::RailFolder(_, name)
            | Owner::Dm(_, name)
            | Owner::RailDm(_, name) => name.clone(),
            Owner::Live { name, .. } => name.clone(),
            Owner::AllDms => shell::rail_dms().into(),
            Owner::Listing(_, name, _) => gelabber_i18n::discovery::actions_more(name),
            Owner::Person(p) => voice::participant_options_label(&p.name),
            Owner::Post(_) => gelabber_i18n::forums::post_menu().into(),
        }
    }
}

/// Draws something of the width it gets, and returns whether the menu closes.
type Draw = dyn Fn(&mut Ui, f32) -> bool + Send + Sync;

/// What stands over the entries: the topic, in the menu of a conversation's
/// name.
#[derive(Clone)]
pub struct Above(pub Arc<Draw>);

impl std::fmt::Debug for Above {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Above")
    }
}

/// The open menu.
#[derive(Clone, Debug)]
pub struct Open {
    pub owner: Owner,
    pub above: Option<Above>,
    /// The row (or its "…") it hangs under.
    pub anchor: Rect,
    /// What takes focus back when it closes.
    pub opener: Option<Id>,
    /// The open submenu, by entry index, and whether focus goes into it.
    pub sub: Option<(usize, bool)>,
    /// Where the menu and its submenu were drawn last.
    pub menu_rect: Option<Rect>,
    pub sub_rect: Option<Rect>,
}

/// Opens `owner`'s menu under `anchor`; `opener` gets the focus back.
pub fn open(ctx: &egui::Context, owner: Owner, anchor: Rect, opener: Option<Id>) {
    open_below(ctx, None, owner, anchor, opener);
}

/// [`open`], with the entries below `above`.
pub fn open_below(
    ctx: &egui::Context,
    above: Option<Above>,
    owner: Owner,
    anchor: Rect,
    opener: Option<Id>,
) {
    state::with(ctx, |s| {
        s.row_menu = Some(Open {
            owner,
            above,
            anchor,
            opener,
            sub: None,
            menu_rect: None,
            sub_rect: None,
        });
    });
    ctx.request_repaint();
}

/// Whether the menu of the row `id` (a channel, category, server or
/// conversation) is open.
pub fn is_open_for(ctx: &egui::Context, id: Uuid) -> bool {
    state::with(ctx, |s| {
        s.row_menu
            .as_ref()
            .is_some_and(|m| !matches!(m.owner, Owner::RailDm(..)) && m.owner.key() == id)
    })
}

/// Whether the menu `opener` opened is open.
pub fn is_open_from(ctx: &egui::Context, opener: Id) -> bool {
    state::with(ctx, |s| {
        s.row_menu
            .as_ref()
            .is_some_and(|m| m.opener == Some(opener))
    })
}

/// Whether the menu of the unread DM `id` on the rail is open.
pub fn is_open_for_rail_dm(ctx: &egui::Context, id: Uuid) -> bool {
    state::with(ctx, |s| {
        s.row_menu
            .as_ref()
            .is_some_and(|m| matches!(&m.owner, Owner::RailDm(dm, _) if *dm == id))
    })
}

/// Umschalt+F10 or the context-menu key on the focused `response`: its
/// row's menu (`isMenuKey`).
pub fn menu_key(ui: &Ui, response: &egui::Response) -> bool {
    response.has_focus()
        && ui.input_mut(|i| {
            shortcut_sheet::take(i, Row::EntryMenu) || shortcut_sheet::take(i, Row::EntryMenuKey)
        })
}

/// What an entry does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    MarkRead,
    /// Every conversation (GEL-225).
    MarkEverythingRead,
    Mute(Option<i64>),
    Unmute,
    /// The muted server (GEL-199) or category (GEL-171) it is in.
    UnmuteAbove,
    /// `None`: as what it follows.
    Level(Option<NotificationLevel>),
    Settings,
    /// A voice channel's "Beitreten" and "Kanal öffnen".
    Join,
    OpenChannel,
    /// The status of a voice channel's call (GEL-162).
    SetStatus,
    ClearStatus,
    /// A channel's address (GEL-310).
    CopyLink,
    /// "Kanal anheften" or "Lösen" (GEL-182).
    PinChannel,
    EditChannel,
    DuplicateChannel,
    DeleteChannel,
    AddChannel,
    RenameCategory,
    DeleteCategory,
    /// "Nach oben" or "Nach unten", on the rail (GEL-189) and in the channel
    /// list (GEL-174).
    Move(Direction),
    /// A server: "Leute einladen", into a folder on the rail or out of it
    /// (GEL-192) and "Server verlassen".
    Invite,
    AddToFolder(Uuid),
    NewFolder,
    LeaveFolder,
    Leave,
    /// A folder on the rail.
    RenameFolder,
    FolderColor(RoleColor),
    Ungroup,
    /// Someone live: "Zuschauen" and their profile.
    Watch,
    Profile,
    /// Entdecken: "Melden" and "Anfrage zurückziehen".
    Report,
    Withdraw,
    /// A conversation: "Anheften" (true) or "Lösen", and "Unterhaltung
    /// schließen" (GEL-282).
    PinDm(bool),
    CloseDm,
    /// A group's "Gruppe verlassen" (GEL-311), after a question.
    LeaveGroup,
    /// The person menu's (GEL-313).
    Person(person_menu::Act),
    /// A post's (GEL-272).
    Post(PostAct),
}

#[derive(Clone, Debug)]
enum Leaf {
    Item {
        label: String,
        icon: Option<Icon>,
        /// A second line: how long a mute still holds.
        hint: Option<String>,
        danger: bool,
        /// Dimmed and does nothing (nothing unread to mark read).
        disabled: bool,
        act: Act,
    },
    Radio {
        label: String,
        checked: bool,
        /// A dot in this colour before the label.
        swatch: Option<RoleColor>,
        act: Act,
    },
    Separator,
}

#[derive(Clone, Debug)]
enum Entry {
    Leaf(Leaf),
    Sub {
        label: &'static str,
        icon: Icon,
        /// A second line: the level that holds.
        hint: Option<String>,
        entries: Vec<Leaf>,
    },
}

fn item(label: &str, icon: Icon, act: Act) -> Entry {
    Entry::Leaf(Leaf::Item {
        label: label.to_owned(),
        icon: Some(icon),
        hint: None,
        danger: false,
        disabled: false,
        act,
    })
}

fn danger(label: &str, act: Act) -> Entry {
    Entry::Leaf(Leaf::Item {
        label: label.to_owned(),
        icon: Some(Icon::Trash),
        hint: None,
        danger: true,
        disabled: false,
        act,
    })
}

/// Which ways an entry can go in its list (`Moves`).
#[derive(Clone, Copy, Debug)]
struct Moves {
    up: bool,
    down: bool,
}

/// The folders a server can go into and whether it is in one
/// (`FolderChoices`).
#[derive(Clone, Debug)]
struct FolderChoices {
    /// The other folders, by what they are called.
    others: Vec<(Uuid, String)>,
    inside: bool,
}

/// `moveEntries`.
fn move_entries(Moves { up, down }: Moves) -> [Entry; 2] {
    let step = |label: &str, icon, direction, possible: bool| {
        Entry::Leaf(Leaf::Item {
            label: label.to_owned(),
            icon: Some(icon),
            hint: None,
            danger: false,
            disabled: !possible,
            act: Act::Move(direction),
        })
    };
    [
        step(
            shell::server_menu_move_up(),
            Icon::ArrowUp,
            Direction::Up,
            up,
        ),
        step(
            shell::server_menu_move_down(),
            Icon::ArrowDown,
            Direction::Down,
            down,
        ),
    ]
}

/// `folderChoices`.
fn folder_choices(choices: FolderChoices) -> Vec<Entry> {
    let leaf = |label: String, icon, act| Leaf::Item {
        label,
        icon,
        hint: None,
        danger: false,
        disabled: false,
        act,
    };
    let mut sub: Vec<Leaf> = choices
        .others
        .into_iter()
        .map(|(id, label)| leaf(label, None, Act::AddToFolder(id)))
        .collect();
    if !sub.is_empty() {
        sub.push(Leaf::Separator);
    }
    sub.push(leaf(
        shell::rail_folder_new().to_owned(),
        Some(Icon::Plus),
        Act::NewFolder,
    ));
    let mut entries = vec![Entry::Sub {
        label: shell::rail_folder_add_to(),
        icon: Icon::Folder,
        hint: None,
        entries: sub,
    }];
    if choices.inside {
        entries.push(item(
            shell::rail_folder_remove(),
            Icon::Close,
            Act::LeaveFolder,
        ));
    }
    entries
}

/// `folderEntries`: the menu of a folder on the rail in `color`.
fn folder_entries(moves: Moves, color: Option<RoleColor>) -> Vec<Entry> {
    let chosen = color.unwrap_or(RoleColor::NoColor);
    let colors = RoleColor::ALL.map(|color| Leaf::Radio {
        label: color_name(color).to_owned(),
        checked: color == chosen,
        swatch: Some(color),
        act: Act::FolderColor(color),
    });
    let mut entries = Vec::from(move_entries(moves));
    entries.extend([
        Entry::Leaf(Leaf::Separator),
        item(shell::rail_folder_rename(), Icon::Pencil, Act::RenameFolder),
        Entry::Sub {
            label: shell::rail_folder_color(),
            icon: Icon::Folder,
            hint: None,
            entries: colors.into(),
        },
        Entry::Leaf(Leaf::Separator),
        item(shell::rail_folder_ungroup(), Icon::Close, Act::Ungroup),
    ]);
    entries
}

/// `serverEntries`: invite for those who may, up and down the rail and into
/// its folders where it can be arranged, and for everyone but the owner a
/// separator and leave.
fn server_entries(
    owner: bool,
    can_invite: bool,
    moves: Option<Moves>,
    folders: Option<FolderChoices>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    if can_invite {
        entries.push(item(shell::server_menu_invite(), Icon::Link, Act::Invite));
    }
    entries.extend(moves.into_iter().flat_map(move_entries));
    entries.extend(folders.into_iter().flat_map(folder_choices));
    if !owner {
        if !entries.is_empty() {
            entries.push(Entry::Leaf(Leaf::Separator));
        }
        entries.push(Entry::Leaf(Leaf::Item {
            label: shell::server_menu_leave().to_owned(),
            icon: Some(Icon::ArrowRight),
            hint: None,
            danger: true,
            disabled: false,
            act: Act::Leave,
        }));
    }
    entries
}

/// Which ways the server or folder `id` can go on the rail.
fn rail_moves(client: &gelabber_client::Client, id: Uuid) -> Moves {
    let beside = client.with_state(|s| s.rail_layout().siblings(id));
    Moves {
        up: beside.first() != Some(&id),
        down: beside.last() != Some(&id),
    }
}

/// Which ways a row of the channel list can go (GEL-174).
fn list_moves(
    client: &gelabber_client::Client,
    server: Uuid,
    row: ListRow,
    unseen: &[Uuid],
) -> Option<Moves> {
    client.with_state(|s| {
        let detail = s.detail(server)?;
        Some(Moves {
            up: detail.stepped(row, Direction::Up, unseen).is_some(),
            down: detail.stepped(row, Direction::Down, unseen).is_some(),
        })
    })
}

/// The rail's folders for the server, where there is another server to
/// share one with.
fn rail_folders(client: &gelabber_client::Client, server: Uuid) -> Option<FolderChoices> {
    let (layout, offered) = client.with_state(|s| (s.rail_layout(), s.servers.len() > 1));
    if !offered {
        return None;
    }
    let own = layout.folder_of(server).map(|(folder, _)| folder.id);
    let others = layout
        .0
        .iter()
        .filter(|item| matches!(item, RailItem::Folder(..)) && Some(item.id()) != own)
        .filter_map(|item| Some((item.id(), rail::order::folder_label(client, item.id())?)))
        .collect();
    Some(FolderChoices {
        others,
        inside: own.is_some(),
    })
}

/// `notificationEntries`: what the menu offers for `target` with `own` and
/// what it `follows` without a level of its own; while the server or
/// category `above` it is muted it offers to unmute that; marking read
/// waits for something `unread`.
fn notification_entries(
    target: &Target,
    own: notify::Setting,
    follows: Option<notify::Follows>,
    above: Option<&MutedAbove>,
    unread: bool,
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<Entry> {
    let label = if target.all_dms {
        shell::row_menu_mark_all_dms_read()
    } else {
        shell::row_menu_mark_read()
    };
    let mut entries = vec![Entry::Leaf(Leaf::Item {
        label: label.to_owned(),
        icon: Some(Icon::CheckCheck),
        hint: None,
        danger: false,
        disabled: !unread,
        act: Act::MarkRead,
    })];
    if target.all_dms {
        return entries;
    }
    let muted = own.is_muted(now);
    // A voice channel's chat in one submenu (design review F22): its level,
    // its mute and the dialog; a submenu holds no submenu, so the mute here
    // holds until it is lifted and the dialog keeps the timed ones. The
    // entries name the chat, not the microphone (design review F6).
    if target.voice_chat {
        let mut sub = levels(own, follows);
        sub.push(Leaf::Separator);
        sub.push(Leaf::Item {
            label: if muted {
                shell::row_menu_unmute_chat()
            } else {
                shell::row_menu_mute_chat()
            }
            .to_owned(),
            icon: Some(Icon::BellOff),
            hint: muted.then(|| notify::muted_line(own.until)),
            danger: false,
            disabled: false,
            act: if muted { Act::Unmute } else { Act::Mute(None) },
        });
        sub.push(Leaf::Separator);
        sub.push(Leaf::Item {
            label: shell::row_menu_notification_settings().to_owned(),
            icon: Some(Icon::Gear),
            hint: None,
            danger: false,
            disabled: false,
            act: Act::Settings,
        });
        entries.push(Entry::Sub {
            label: shell::row_menu_chat_notifications(),
            icon: Icon::Bell,
            hint: None,
            entries: sub,
        });
        return entries;
    }
    entries.push(if muted {
        Entry::Leaf(Leaf::Item {
            label: shell::row_menu_unmute().into(),
            // Where "Stummschalten" was, with its icon: the levels keep
            // the bell.
            icon: Some(Icon::BellOff),
            hint: Some(notify::muted_line(own.until)),
            danger: false,
            disabled: false,
            act: Act::Unmute,
        })
    } else if let Some(above) = above {
        // Muting this too would change nothing you notice.
        Entry::Leaf(Leaf::Item {
            label: if above.scope == SettingScope::Category {
                shell::row_menu_unmute_category()
            } else {
                shell::row_menu_unmute_server()
            }
            .into(),
            icon: Some(Icon::BellOff),
            hint: Some(shell::row_menu_muted_through(&above.name)),
            danger: false,
            disabled: false,
            act: Act::UnmuteAbove,
        })
    } else {
        Entry::Sub {
            label: shell::row_menu_mute(),
            icon: Icon::BellOff,
            hint: None,
            entries: notify::MUTES
                .iter()
                .map(|(label, minutes)| Leaf::Item {
                    label: label().to_owned(),
                    icon: None,
                    hint: None,
                    danger: false,
                    disabled: false,
                    act: Act::Mute(*minutes),
                })
                .collect(),
        }
    });
    // A conversation has no level of its own: every message is for you.
    if !target.dm {
        entries.push(Entry::Sub {
            label: shell::row_menu_notify_about(),
            icon: Icon::Bell,
            hint: Some(level_hint(own.level, follows)),
            entries: levels(own, follows),
        });
    }
    entries.push(item(
        shell::row_menu_notification_settings(),
        Icon::Gear,
        Act::Settings,
    ));
    entries
}

/// The level choices (`levelEntries`): what the target follows where it
/// follows something, then each level.
fn levels(own: notify::Setting, follows: Option<notify::Follows>) -> Vec<Leaf> {
    let mut levels = Vec::new();
    if let Some(follows) = follows {
        levels.push(Leaf::Radio {
            label: follows.label(),
            checked: own.level.is_none(),
            swatch: None,
            act: Act::Level(None),
        });
    }
    for (level, label) in notify::LEVELS {
        levels.push(Leaf::Radio {
            label: label().to_owned(),
            checked: if follows.is_some() {
                own.level == Some(level)
            } else {
                own.level.unwrap_or_default() == level
            },
            swatch: None,
            act: Act::Level(Some(level)),
        });
    }
    levels
}

/// The level `level` comes to (`levelHint`): its name, or for a target
/// that `follows` something what that is: "Wie die Kategorie (…)", "Wie der
/// Server (…)", a server's "Server-Standard: …" (GEL-203).
fn level_hint(level: Option<NotificationLevel>, follows: Option<notify::Follows>) -> String {
    match (level, follows) {
        (None, Some(follows)) => follows.label(),
        (level, _) => notify::level_name(level.unwrap_or_default()).to_owned(),
    }
}

/// What a menu's notification change says once it went through (GEL-195):
/// a notice with "Rückgängig", which saves `own`, the target's setting
/// before it, back. Marking read says so with [`marked_read`]; nothing
/// else confirms.
fn confirmation(
    act: Act,
    target: &Target,
    own: notify::Setting,
    follows: Option<notify::Follows>,
    above: Option<&MutedAbove>,
) -> Option<Notice> {
    let name = &target.name;
    if act == Act::UnmuteAbove {
        // Rückgängig mutes the server or category again as it was.
        let above = above?;
        return Some(Notice::Undoable {
            text: notifications::done_unmuted(&above.name),
            undo: Undo::Notifications(before(above.scope, above.id, above.setting)),
        });
    }
    let text = match act {
        Act::Mute(minutes) => {
            match minutes.and_then(|m| notify::MUTES.iter().find(|(.., at)| *at == Some(m))) {
                Some((length, ..)) => notifications::done_muted(name, length()),
                None => notifications::done_muted_forever(name),
            }
        }
        Act::Unmute => notifications::done_unmuted(name),
        Act::Level(level) => notifications::done_level(name, &level_hint(level, follows)),
        _ => return None,
    };
    Some(Notice::Undoable {
        text,
        undo: Undo::Notifications(before(target.scope, target.id, own)),
    })
}

/// What "Rückgängig" saves back: `own`, the setting before a change.
fn before(scope: SettingScope, id: Uuid, own: notify::Setting) -> NotificationSetting {
    NotificationSetting {
        scope,
        id,
        level: own.level,
        muted: own.muted,
        muted_until: own.until,
        voice: own.voice,
        live: own.live,
        suppress_everyone: own.suppress_everyone,
    }
}

/// What marking `target` read says once it went through, with
/// "Rückgängig" (GEL-225).
fn marked_read(target: &Target) -> String {
    if target.all_dms {
        notifications::done_all_dms_read().into()
    } else {
        notifications::done_marked_read(&target.name)
    }
}

/// How long until `owner`'s timed mute ends or the next minute starts,
/// whichever is first: the menu's mute line changes no sooner.
fn timed_mute_wait(app: &AppCtx, owner: &Owner) -> Option<std::time::Duration> {
    let target = owner.target()?;
    let now = app.client.http().server_now();
    let own = app
        .client
        .with_state(|s| notify::setting_of(s, target.scope, target.id));
    let until = own.until.filter(|_| own.is_muted(now))?;
    Some(until_next_minute(now, until))
}

fn until_next_minute(
    now: chrono::DateTime<chrono::Utc>,
    until: chrono::DateTime<chrono::Utc>,
) -> std::time::Duration {
    use chrono::Timelike;
    let into = std::time::Duration::new(u64::from(now.second()), now.nanosecond() % 1_000_000_000);
    let minute = std::time::Duration::from_secs(60).saturating_sub(into);
    let end = (until - now).to_std().unwrap_or_default();
    minute.min(end).max(std::time::Duration::from_millis(10))
}

/// Every entry of `owner`'s menu; `manage` whether the user manages
/// channels (edit and delete).
fn entries(ctx: &egui::Context, app: &AppCtx, owner: &Owner) -> Vec<Entry> {
    let now = app.client.http().server_now();
    let manage = match owner {
        Owner::Channel(server, _) | Owner::Category(server, _) => app.client.with_state(|s| {
            s.server(*server)
                .is_some_and(|me| me.can(gelabber_client::Permission::ManageChannels))
        }),
        _ => false,
    };
    let mut out = match owner.target() {
        Some(target) => {
            let (own, follows, above, unread) = app.client.with_state(|s| {
                (
                    notify::setting_of(s, target.scope, target.id),
                    notify::follows(s, &target),
                    muted_above(s, &target, now),
                    notify::has_unread(s, &target),
                )
            });
            notification_entries(&target, own, follows, above.as_ref(), unread, now)
        }
        None => Vec::new(),
    };
    if let Owner::AllDms = owner {
        let unread = app.client.with_state(notify::anything_unread);
        out.push(Entry::Leaf(Leaf::Item {
            label: shell::mark_everything_read().to_owned(),
            icon: Some(Icon::CheckCheck),
            hint: None,
            danger: false,
            disabled: !unread,
            act: Act::MarkEverythingRead,
        }));
    }
    // The list as the user has it, for a channel's entries.
    let personal = match owner {
        Owner::Channel(server, _) => {
            let detail = app.client.with_state(|s| s.detail(*server).cloned());
            detail.map(|detail| Personal::of(ctx, app, &detail))
        }
        _ => None,
    };
    if let Owner::Channel(_, ch) = owner {
        out.push(Entry::Leaf(Leaf::Separator));
        out.push(item(
            gelabber_i18n::chat::place_link_copy(),
            Icon::Link,
            Act::CopyLink,
        ));
        if let Some(Personal { pinned, .. }) = &personal {
            let way = |direction| PinMove::step(pinned, ch.id, direction).is_some();
            if pinned.contains(&ch.id) {
                let label = shell::row_menu_unpin_channel();
                out.push(item(label, Icon::Pin, Act::PinChannel));
                out.extend(move_entries(Moves {
                    up: way(Direction::Up),
                    down: way(Direction::Down),
                }));
            } else {
                let label = shell::row_menu_pin_channel();
                out.push(item(label, Icon::Pin, Act::PinChannel));
            }
        }
    }
    match owner {
        Owner::Channel(server, ch) if manage => {
            out.push(Entry::Leaf(Leaf::Separator));
            out.push(item(
                shell::row_menu_edit_channel(),
                Icon::Pencil,
                Act::EditChannel,
            ));
            out.push(item(
                shell::row_menu_duplicate_channel(),
                Icon::Copy,
                Act::DuplicateChannel,
            ));
            // A pinned channel moves among the pinned ones.
            let shared = personal.filter(|p| !p.pinned.contains(&ch.id));
            let moves = shared
                .and_then(|p| list_moves(app.client, *server, ListRow::Channel(ch.id), &p.unseen));
            out.extend(moves.into_iter().flat_map(move_entries));
            out.push(Entry::Leaf(Leaf::Separator));
            out.push(danger(
                shell::channels_delete_channel_confirm(),
                Act::DeleteChannel,
            ));
        }
        Owner::Category(server, cat) if manage => {
            if !out.is_empty() {
                out.push(Entry::Leaf(Leaf::Separator));
            }
            out.push(item(
                shell::row_menu_create_channel_here(),
                Icon::Plus,
                Act::AddChannel,
            ));
            out.push(item(
                shell::row_menu_edit_category(),
                Icon::Pencil,
                Act::RenameCategory,
            ));
            let moves = list_moves(app.client, *server, ListRow::Category(cat.id), &[]);
            out.extend(moves.into_iter().flat_map(move_entries));
            out.push(Entry::Leaf(Leaf::Separator));
            out.push(danger(
                shell::channels_delete_category_confirm(),
                Act::DeleteCategory,
            ));
        }
        Owner::Server(id, _) => {
            // A preview of the server as a role (GEL-110) changes nothing:
            // no invite and no leaving, as in the channel list's menu.
            let previewing = app.client.with_state(|s| s.previewing(*id));
            let (owner, can_invite) = app.client.with_state(|s| {
                s.server(*id).map_or((false, false), |me| {
                    (me.role == gelabber_client::Role::Owner, me.may_invite())
                })
            });
            if !previewing {
                let moves = Some(rail_moves(app.client, *id));
                let folders = rail_folders(app.client, *id);
                out.push(Entry::Leaf(Leaf::Separator));
                out.extend(server_entries(owner, can_invite, moves, folders));
            }
        }
        // No entries close the menu of a folder that is gone.
        Owner::RailFolder(id, _) => {
            let color = app
                .client
                .with_state(|s| Some(s.rail_layout().folder(*id)?.0.role_color()));
            if let Some(color) = color {
                out.extend(folder_entries(rail_moves(app.client, *id), color));
            }
        }
        // No entries close the menu: it does not outlast the Live.
        Owner::Live {
            server,
            channel,
            user,
            ..
        } => {
            if let Some(label) =
                crate::screens::voice::hint::watch_offer(app, *server, *channel, *user)
            {
                out.push(item(label, Icon::Eye, Act::Watch));
                out.push(item(
                    crate::screens::voice::session::profile_label(app, *server, *channel),
                    Icon::Users,
                    Act::Profile,
                ));
            }
        }
        Owner::Person(person) => out.extend(person_leaves(ctx, app, person)),
        Owner::Post(post) => out.extend(post_leaves(ctx, app, *post)),
        // A conversation's menu: its own entries (GEL-282), then the
        // person's (GEL-313).
        Owner::Dm(id, _) | Owner::RailDm(id, _) => {
            if matches!(owner, Owner::Dm(..))
                && let Some(dm) = app
                    .client
                    .with_state(|s| s.dms.iter().find(|d| d.id() == *id).cloned())
            {
                out.extend(dm_entries(&dm));
            }
            if let Some(person) = dm_person(app, *id) {
                let leaves = person_leaves(ctx, app, &person);
                if !leaves.is_empty() {
                    out.push(Entry::Leaf(Leaf::Separator));
                    out.extend(leaves);
                }
            }
        }
        // `listingMenuActions`: "Melden" always, also to members, and
        // "Anfrage zurückziehen" while a request waits.
        Owner::Listing(_, _, pending) => {
            let plain = |label: &str, act| {
                Entry::Leaf(Leaf::Item {
                    label: label.to_owned(),
                    icon: None,
                    hint: None,
                    danger: false,
                    disabled: false,
                    act,
                })
            };
            out.push(plain(
                gelabber_i18n::discovery::actions_report(),
                Act::Report,
            ));
            if *pending {
                out.push(plain(
                    gelabber_i18n::discovery::actions_withdraw(),
                    Act::Withdraw,
                ));
            }
        }
        _ => {}
    }
    // "Beitreten" and "Kanal öffnen" lead a voice channel's menu, apart from
    // what follows.
    if let Owner::Channel(server, ch) = owner
        && ch.kind == ChannelKind::Voice
    {
        let mut lead = Vec::new();
        if super::channel_sidebar::offers_join(app, *server, ch) {
            lead.push(item(shell::row_menu_join(), Icon::Phone, Act::Join));
        }
        lead.push(item(
            shell::row_menu_open_channel(),
            Icon::ArrowRight,
            Act::OpenChannel,
        ));
        let rights = app.client.with_state(|s| s.status_rights(*server, ch.id));
        if rights.set {
            lead.push(item(voice::call_status_set(), Icon::Smile, Act::SetStatus));
        }
        if rights.clear {
            lead.push(item(
                voice::call_status_clear(),
                Icon::Trash,
                Act::ClearStatus,
            ));
        }
        lead.push(Entry::Leaf(Leaf::Separator));
        out.splice(0..0, lead);
    }
    out
}

/// A conversation row's own entries (GEL-282): "Anheften" or "Lösen" by
/// its pin, and "Unterhaltung schließen" but for a message request, which
/// its recipient declines instead. A group is never closed, only left
/// (GEL-311).
fn dm_entries(conversation: &gelabber_client::Conversation) -> Vec<Entry> {
    use gelabber_client::Conversation;
    let pin = match conversation.pinned_at() {
        Some(_) => item(dms::row_unpin(), Icon::Pin, Act::PinDm(false)),
        None => item(dms::row_pin(), Icon::Pin, Act::PinDm(true)),
    };
    let mut out = vec![Entry::Leaf(Leaf::Separator), pin];
    match conversation {
        Conversation::Dm(dm) if dm.request.is_none() => {
            out.push(item(dms::row_close(), Icon::Close, Act::CloseDm));
        }
        Conversation::Dm(_) => {}
        Conversation::Group(_) => {
            out.push(Entry::Leaf(Leaf::Item {
                label: dms::group_leave().to_owned(),
                icon: Some(Icon::ArrowRight),
                hint: None,
                danger: true,
                disabled: false,
                act: Act::LeaveGroup,
            }));
        }
    }
    out
}

/// The person menu's entries as the menu's own.
fn person_leaves(ctx: &egui::Context, app: &AppCtx, person: &Person) -> Vec<Entry> {
    person_menu::entries(ctx, app, person)
        .into_iter()
        .map(|entry| {
            Entry::Leaf(match entry {
                person_menu::Entry::Act(act) => Leaf::Item {
                    label: act.label().to_owned(),
                    icon: Some(act.icon()),
                    hint: None,
                    danger: act.danger(),
                    disabled: false,
                    act: Act::Person(act),
                },
                person_menu::Entry::Separator => Leaf::Separator,
            })
        })
        .collect()
}

/// A post's entries as the menu's own.
fn post_leaves(ctx: &egui::Context, app: &AppCtx, post: Uuid) -> Vec<Entry> {
    let leaf = |entry| match entry {
        post_menu::Entry::Separator => Leaf::Separator,
        post_menu::Entry::Act {
            act,
            label,
            icon,
            disabled,
        } => Leaf::Item {
            label: label.to_owned(),
            icon: Some(icon),
            hint: None,
            danger: act == PostAct::Delete,
            disabled,
            act: Act::Post(act),
        },
    };
    let entries = post_menu::entries(ctx, app, post);
    entries.into_iter().map(leaf).map(Entry::Leaf).collect()
}

/// The person a DM is with.
fn dm_person(app: &AppCtx, dm: Uuid) -> Option<Person> {
    app.client.with_state(|s| {
        let peer = &s.dm(dm)?.peer;
        Some(Person::new(peer.id, peer.name.clone(), Surface::DmRow).deleted(peer.deleted))
    })
}

pub(crate) fn item_id(level: usize, index: usize) -> Id {
    Id::unique(("row-menu-item", level, index))
}

/// The focusable entries of a level, by their index in it.
fn focusable(entries: &[Leaf]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !matches!(e, Leaf::Separator))
        .map(|(i, _)| i)
        .collect()
}

/// ↑/↓/Pos1/Ende within one level (focus wraps), when focus is on one of
/// its entries; the arrows are the menu's, not egui's spatial moves.
pub(crate) fn walk(ui: &Ui, level: usize, indices: &[usize]) {
    let focused = ui.memory(|m| m.focused());
    let Some(at) = indices
        .iter()
        .position(|i| focused == Some(item_id(level, *i)))
    else {
        return;
    };
    if let Some(id) = focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
    }
    let n = indices.len();
    let next = ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            Some((at + 1) % n)
        } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            Some((at + n - 1) % n)
        } else if i.consume_key(Modifiers::NONE, Key::Home) {
            Some(0)
        } else if i.consume_key(Modifiers::NONE, Key::End) {
            Some(n - 1)
        } else {
            None
        }
    });
    if let Some(next) = next {
        ui.memory_mut(|m| m.request_focus(item_id(level, indices[next])));
        crate::widgets::set_keyboard_focus(ui.ctx(), true);
    }
}

/// What a frame of the menu asks for.
enum Pick {
    Act(Act),
    /// Open (focus into it) or close a submenu.
    OpenSub(usize, bool),
    CloseSub,
}

/// Draws the open menu, if any, and does what is picked. Call before the
/// pages: it takes Esc and the arrows first.
pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    let ctx = ui.ctx().clone();
    let Some(open) = state::with(&ctx, |s| s.row_menu.clone()) else {
        return;
    };
    let entries = entries(&ctx, app, &open.owner);
    if entries.is_empty() {
        state::with(&ctx, |s| s.row_menu = None);
        return;
    }
    // A timed mute listed: its line and its end are shown by the minute.
    if let Some(wait) = timed_mute_wait(app, &open.owner) {
        ctx.request_repaint_after(wait);
    }
    let longest_sub = entries
        .iter()
        .map(|entry| match entry {
            Entry::Sub { entries, .. } => entries.len(),
            Entry::Leaf(_) => 0,
        })
        .max()
        .unwrap_or_default();
    let focus_in_menu = |ctx: &egui::Context| {
        let focused = ctx.memory(|m| m.focused());
        focused.is_some_and(|f| {
            (0..2).any(|level| (0..entries.len().max(longest_sub)).any(|i| item_id(level, i) == f))
        })
    };

    // Esc: the submenu first, then the menu; focus goes back. The menu
    // stays drawn while only its submenu closes (a frame without it would
    // open it anew, with focus on its first entry).
    let mut open = open;
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        match open.sub {
            Some((index, _)) => {
                ctx.memory_mut(|m| m.request_focus(item_id(0, index)));
                open.sub = None;
                state::with(&ctx, |s| {
                    if let Some(m) = s.row_menu.as_mut() {
                        m.sub = None;
                    }
                });
            }
            None => {
                close(&ctx, &open, true);
                return;
            }
        }
    }
    // A submenu opened by a key takes the focus until its first entry has
    // it (a pass may be discarded while the submenu measures itself).
    if let Some((index, true)) = open.sub
        && ctx
            .memory(|m| m.focused())
            .is_some_and(|f| (0..longest_sub).any(|i| f == item_id(1, i)))
    {
        open.sub = Some((index, false));
        state::with(&ctx, |s| {
            if let Some(m) = s.row_menu.as_mut() {
                m.sub = Some((index, false));
            }
        });
    }

    let top_leaves: Vec<Leaf> = entries
        .iter()
        .map(|e| match e {
            Entry::Leaf(leaf) => leaf.clone(),
            Entry::Sub { label, hint, .. } => Leaf::Item {
                label: (*label).to_owned(),
                icon: None,
                hint: hint.clone(),
                danger: false,
                disabled: false,
                act: Act::Settings,
            },
        })
        .collect();
    walk(ui, 0, &focusable(&top_leaves));
    let sub_entries = open.sub.and_then(|(i, _)| match entries.get(i) {
        Some(Entry::Sub { entries, .. }) => Some(entries.clone()),
        _ => None,
    });
    if let Some(sub) = &sub_entries {
        walk(ui, 1, &focusable(sub));
    }
    // → on a submenu's entry opens it; ← in a submenu goes back.
    let focused = ctx.memory(|m| m.focused());
    let mut pick: Option<Pick> = None;
    for (i, entry) in entries.iter().enumerate() {
        if matches!(entry, Entry::Sub { .. })
            && focused == Some(item_id(0, i))
            && ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, Key::ArrowRight))
        {
            pick = Some(Pick::OpenSub(i, true));
        }
    }
    if let Some((index, _)) = open.sub
        && sub_entries
            .as_ref()
            .is_some_and(|sub| (0..sub.len()).any(|i| focused == Some(item_id(1, i))))
        && ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, Key::ArrowLeft))
    {
        ctx.memory_mut(|m| m.request_focus(item_id(0, index)));
        pick = Some(Pick::CloseSub);
    }

    let mut width = menu_width(ui, &entries);
    if open.above.is_some() {
        width = width.max(ABOVE.min(ctx.content_rect().width() - 40.0));
    }
    let menu_label = open.owner.label();
    let mut trigger_rects = vec![Rect::NOTHING; entries.len()];
    let mut menu_rect = None;
    let mut left = false;
    let shown = Popover::new(("row-menu", open.owner.key()), open.anchor)
        .also_inside(open.sub.and(open.sub_rect))
        .show(&ctx, |ui| {
            let panel = popover::panel(ui.ctx());
            menu_rect = Some(panel);
            // `role="menu"` named by its row.
            let named = ui.interact(panel, Id::unique("row-menu-name"), Sense::hover());
            crate::widgets::announce(&named, egui::Role::Menu, &menu_label);
            ui.spacing_mut().item_spacing.y = 2.0;
            if let Some(Above(draw)) = &open.above {
                left |= draw(ui, width);
                leaf_row(ui, item_id(0, entries.len()), &Leaf::Separator, width);
            }
            let mut picked = None;
            for (i, entry) in entries.iter().enumerate() {
                match entry {
                    Entry::Leaf(leaf) => {
                        let response = leaf_row(ui, item_id(0, i), leaf, width);
                        if let Some(response) = response {
                            if response.hovered() && open.sub.is_some() {
                                picked = Some(Pick::CloseSub);
                            }
                            if response.clicked()
                                && let Some(act) = leaf_act(leaf)
                            {
                                picked = Some(Pick::Act(act));
                            }
                        }
                    }
                    Entry::Sub {
                        label, icon, hint, ..
                    } => {
                        let expanded = open.sub.is_some_and(|(s, _)| s == i);
                        let response = row(
                            ui,
                            item_id(0, i),
                            RowLook {
                                label,
                                icon: Some(*icon),
                                hint: hint.as_deref(),
                                aside: None,
                                danger: false,
                                disabled: false,
                                checked: None,
                                swatch: None,
                                expanded: Some(expanded),
                            },
                            width,
                        );
                        trigger_rects[i] = response.rect;
                        let keyboard = !ui.input(|inp| inp.pointer.any_click());
                        if response.clicked() {
                            picked = Some(if expanded && !keyboard {
                                Pick::CloseSub
                            } else {
                                Pick::OpenSub(i, keyboard)
                            });
                        } else if response.hovered() && !expanded {
                            picked = Some(Pick::OpenSub(i, false));
                        }
                    }
                }
            }
            picked
        });
    let Some(picked) = shown else {
        // A press outside, a right one too: a row opens its own menu once
        // the button is released (`secondary_clicked`).
        close(&ctx, &open, false);
        return;
    };
    if left {
        close(&ctx, &open, false);
        return;
    }
    pick = pick.or(picked);

    // The submenu beside the menu.
    let mut sub_rect = None;
    if let (Some((index, focus)), Some(sub), Some(menu)) = (open.sub, &sub_entries, menu_rect) {
        let anchor = trigger_rects[index];
        let width = leaves_width(ui, sub);
        let first = (0..sub.len()).find(|i| !matches!(sub[*i], Leaf::Separator));
        let sub_shown = Popover::new(("row-submenu", open.owner.key(), index), anchor)
            .beside(menu)
            .takes_focus(false)
            .show(&ctx, |ui| {
                let panel = popover::panel(ui.ctx());
                sub_rect = Some(panel);
                let named = ui.interact(panel, Id::unique("row-submenu-name"), Sense::hover());
                if let Some(Entry::Sub { label, .. }) = entries.get(index) {
                    crate::widgets::announce(&named, egui::Role::Menu, label);
                }
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut picked = None;
                for (i, leaf) in sub.iter().enumerate() {
                    let id = item_id(1, i);
                    if focus && Some(i) == first {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    let Some(response) = leaf_row(ui, id, leaf, width) else {
                        continue;
                    };
                    if response.clicked() {
                        picked = leaf_act(leaf);
                    }
                }
                picked
            });
        if focus {
            crate::widgets::set_keyboard_focus(&ctx, true);
        }
        if let Some(Some(act)) = sub_shown {
            pick = Some(Pick::Act(act));
        }
    }

    // Another frame only when something moved or was picked: the rects
    // feed the next frame's hit tests, a pick changes the menu.
    let changed = open.menu_rect != menu_rect || open.sub_rect != sub_rect || pick.is_some();
    state::with(&ctx, |s| {
        if let Some(m) = s.row_menu.as_mut() {
            m.menu_rect = menu_rect;
            m.sub_rect = sub_rect;
        }
    });
    match pick {
        None => {}
        Some(Pick::OpenSub(index, focus)) => state::with(&ctx, |s| {
            if let Some(m) = s.row_menu.as_mut()
                && (m.sub.map(|(i, _)| i) != Some(index) || focus)
            {
                m.sub = Some((index, focus));
            }
        }),
        Some(Pick::CloseSub) => state::with(&ctx, |s| {
            if let Some(m) = s.row_menu.as_mut() {
                m.sub = None;
            }
        }),
        Some(Pick::Act(act)) => {
            let refocus = focus_in_menu(&ctx);
            // The row is drawn after the menu, with the focus again: the
            // key that picked the entry would click it too.
            ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Enter);
                i.consume_key(Modifiers::NONE, Key::Space);
            });
            close(&ctx, &open, refocus);
            run(&ctx, app, &open.owner, act);
        }
    }
    if changed {
        ctx.request_repaint();
    }
}

/// Closes the menu; `refocus` gives the focus back to its opener.
fn close(ctx: &egui::Context, open: &Open, refocus: bool) {
    state::with(ctx, |s| s.row_menu = None);
    if refocus && let Some(opener) = open.opener {
        ctx.memory_mut(|m| m.request_focus(opener));
    }
}

/// What picking `leaf` does; a disabled entry does nothing.
fn leaf_act(leaf: &Leaf) -> Option<Act> {
    match leaf {
        Leaf::Item { disabled: true, .. } | Leaf::Separator => None,
        Leaf::Item { act, .. } | Leaf::Radio { act, .. } => Some(*act),
    }
}

fn run(ctx: &egui::Context, app: &mut AppCtx, owner: &Owner, act: Act) {
    let now = app.client.http().server_now();
    if let Some(target) = owner.target() {
        let (own, follows, above) = app.client.with_state(|s| {
            (
                notify::setting_of(s, target.scope, target.id),
                notify::follows(s, &target),
                muted_above(s, &target, now),
            )
        });
        let done = confirmation(act, &target, own, follows, above.as_ref());
        let to = notify::setting_target(target.scope, target.id);
        let client = app.client;
        match act {
            Act::MarkRead => {
                return client
                    .mark_read_with_undo(notify::read_target(&target), marked_read(&target));
            }
            Act::MarkEverythingRead => return notify::mark_everything_read(client),
            Act::Mute(minutes) => {
                return client.set_notifications_from_menu(to, own.mute(minutes), done);
            }
            Act::Unmute => return client.set_notifications_from_menu(to, own.unmute(), done),
            Act::UnmuteAbove => {
                if let Some(above) = above {
                    let to = notify::setting_target(above.scope, above.id);
                    client.set_notifications_from_menu(to, above.setting.unmute(), done);
                }
                return;
            }
            Act::Level(level) => {
                let body = own.with_level(level, now);
                return client.set_notifications_from_menu(to, body, done);
            }
            Act::Settings => return overlays::open_notifications(ctx, target),
            _ => {}
        }
    }
    match (owner, act) {
        (Owner::Channel(server, ch), Act::Join) => {
            // The menu gave the focus back to what opened it.
            super::channel_sidebar::focus_link_from_actions(ctx, ch.id);
            crate::screens::voice::session::join_and_open(ctx, app, *server, ch.id);
        }
        (Owner::Channel(server, ch), Act::OpenChannel) => {
            super::channel_sidebar::open_from_menu(ctx, app, *server, ch)
        }
        (Owner::Channel(server, ch), Act::SetStatus) => {
            let status = app
                .client
                .with_state(|s| s.call(*server, ch.id)?.status.clone());
            call_status::open(ctx, *server, ch.id, status.as_deref());
        }
        (Owner::Channel(server, ch), Act::ClearStatus) => {
            app.client.set_voice_status(*server, ch.id, "")
        }
        (Owner::Channel(server, ch), Act::CopyLink) => {
            let path = crate::route::Route::Channel(*server, ch.id).path();
            let link = app.client.http().url(&path);
            crate::screens::chat::clipboard::copy_place_link(ctx, &link, app.toasts);
        }
        (Owner::Channel(server, ch), Act::PinChannel) => {
            super::channel_moves::toggle_pin(ctx, app, *server, ch.id)
        }
        (Owner::Channel(server, ch), Act::EditChannel) => {
            super::dialogs::open_channel(ctx, *server, Some(ch), ch.category_id)
        }
        (Owner::Channel(server, ch), Act::DuplicateChannel) => {
            super::dialogs::open_duplicate(ctx, app, *server, ch)
        }
        (Owner::Channel(server, ch), Act::DeleteChannel) => {
            super::dialogs::confirm_delete_channel(ctx, *server, ch)
        }
        (Owner::Category(server, cat), Act::AddChannel) => {
            super::dialogs::open_channel(ctx, *server, None, Some(cat.id))
        }
        (Owner::Category(server, cat), Act::RenameCategory) => {
            super::dialogs::open_category(ctx, *server, Some(cat))
        }
        (Owner::Category(server, cat), Act::DeleteCategory) => {
            super::dialogs::confirm_delete_category(ctx, *server, cat)
        }
        (Owner::Channel(server, ch), Act::Move(direction)) => {
            let row = ListRow::Channel(ch.id);
            super::channel_moves::step(ctx, app, *server, row, direction)
        }
        (Owner::Category(server, cat), Act::Move(direction)) => {
            let row = ListRow::Category(cat.id);
            super::channel_moves::step(ctx, app, *server, row, direction)
        }
        (Owner::Server(server, name), Act::Invite) => {
            super::dialogs::open_invite(ctx, *server, name)
        }
        (Owner::Server(id, _) | Owner::RailFolder(id, _), Act::Move(direction)) => {
            rail::order::step(ctx, app.client, *id, direction)
        }
        (Owner::Server(server, _), Act::AddToFolder(folder)) => {
            rail::order::add_to(ctx, app.client, *server, folder)
        }
        (Owner::Server(server, _), Act::NewFolder) => rail::folder_dialog::open_new(ctx, *server),
        (Owner::Server(server, _), Act::LeaveFolder) => {
            rail::order::take_out(ctx, app.client, *server)
        }
        (Owner::RailFolder(folder, _), Act::RenameFolder) => {
            let name = app
                .client
                .with_state(|s| s.rail_layout().folder(*folder)?.0.name.clone());
            rail::folder_dialog::open_rename(ctx, *folder, name)
        }
        (Owner::RailFolder(folder, _), Act::FolderColor(color)) => {
            rail::order::relabel(app.client, *folder, |look| {
                let color = Some(color).filter(|color| *color != RoleColor::NoColor);
                look.color = color.map(|color| color.name().to_owned());
            })
        }
        (Owner::RailFolder(folder, _), Act::Ungroup) => {
            rail::order::ungroup(ctx, app.client, *folder)
        }
        (Owner::Server(server, name), Act::Leave) => {
            overlays::ask(ctx, overlays::Question::leave(*server, name))
        }
        (
            Owner::Live {
                server,
                channel,
                user,
                ..
            },
            Act::Watch,
        ) => crate::screens::voice::hint::join_to_watch(ctx, app, *server, *channel, &[*user]),
        (Owner::Live { server, user, .. }, Act::Profile) => {
            overlays::open_member(ctx, *server, *user)
        }
        (Owner::Listing(server, name, _), Act::Report) => overlays::open_report(
            ctx,
            overlays::report::Target::Server {
                id: *server,
                name: name.clone(),
            },
        ),
        (Owner::Listing(server, ..), Act::Withdraw) => {
            crate::screens::discover::withdraw(ctx, app, *server)
        }
        (Owner::Dm(id, _), Act::PinDm(pinned)) => app.client.pin_dm(*id, pinned),
        (Owner::Dm(id, _), Act::CloseDm) => {
            // The open conversation gives way to the list's page.
            if *app.nav.route() == crate::route::Route::Dm(*id) {
                app.nav.replace("/d");
            }
            app.client.close_dm(*id, dms::row_closed().to_owned());
        }
        (Owner::Dm(id, name), Act::LeaveGroup) => {
            overlays::ask(ctx, overlays::confirm::Question::leave_group(*id, name));
        }
        (Owner::Person(person), Act::Person(act)) => person_menu::run(ctx, app, person, act),
        (Owner::Post(post), Act::Post(act)) => post_menu::run(ctx, app, *post, act),
        (Owner::Dm(dm, _) | Owner::RailDm(dm, _), Act::Person(act)) => {
            if let Some(person) = dm_person(app, *dm) {
                person_menu::run(ctx, app, &person, act);
            }
        }
        _ => {}
    }
}

/// How an entry looks.
#[derive(Default)]
pub(crate) struct RowLook<'a> {
    pub label: &'a str,
    pub icon: Option<Icon>,
    pub hint: Option<&'a str>,
    /// As `hint`, but small at the right of the label's line.
    pub aside: Option<&'a str>,
    pub danger: bool,
    pub disabled: bool,
    /// A radio entry: whether it is the one set.
    pub checked: Option<bool>,
    /// A radio entry's colour, as a dot before its label.
    pub swatch: Option<RoleColor>,
    /// A submenu's entry: whether it is open.
    pub expanded: Option<bool>,
}

fn leaf_row(ui: &mut Ui, id: Id, leaf: &Leaf, width: f32) -> Option<egui::Response> {
    match leaf {
        Leaf::Separator => {
            // `hr`: 1px border line, margin 4px 6px.
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, 9.0), Sense::hover());
            let theme = Theme::of(ui.ctx());
            hairline_h(
                ui.painter(),
                &theme,
                r.left() + 6.0..=r.right() - 6.0,
                r.top() + 4.0,
            );
            None
        }
        Leaf::Item {
            label,
            icon,
            hint,
            danger,
            disabled,
            ..
        } => Some(row(
            ui,
            id,
            RowLook {
                label,
                icon: *icon,
                hint: hint.as_deref(),
                aside: None,
                danger: *danger,
                disabled: *disabled,
                checked: None,
                swatch: None,
                expanded: None,
            },
            width,
        )),
        Leaf::Radio {
            label,
            checked,
            swatch,
            ..
        } => Some(row(
            ui,
            id,
            RowLook {
                label,
                icon: None,
                hint: None,
                aside: None,
                danger: false,
                disabled: false,
                checked: Some(*checked),
                swatch: *swatch,
                expanded: None,
            },
            width,
        )),
    }
}

/// `.shell-menu-item`: 36 high (more with a hint: padding 6 around two
/// lines), radius 5, 18px icon at 10, label at 38, hover fill; a radio's
/// check in the accent's text colour, a submenu's chevron at the end. A
/// disabled one is subtle, without hover, and still takes the arrow keys.
pub(crate) fn row(ui: &mut Ui, id: Id, look: RowLook<'_>, width: f32) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let color = if look.disabled {
        c.subtle
    } else if look.danger {
        c.danger
    } else {
        c.text
    };
    let label = Block::single(ui, look.label, text::UI, color);
    let hint = look.hint.map(|h| Block::single(ui, h, text::META, c.muted));
    let height = match &hint {
        Some(h) => (6.0 + label.height() + h.height() + 6.0).max(36.0),
        None => 36.0,
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let role = match (look.checked, look.expanded) {
        (Some(_), _) => egui::Role::MenuItemRadio,
        _ => egui::Role::MenuItem,
    };
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(role, !look.disabled, look.label);
        info.selected = look.checked;
        info
    });
    // The hint is the entry's description (`aria-describedby`), not its name.
    if let Some(hint) = look.hint.or(look.aside) {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(hint));
    }
    popover::focus_first(&response);
    let painter = ui.painter();
    if (response.hovered() && !look.disabled) || look.expanded == Some(true) {
        common::fill(painter, rect, theme.radius.sm, c.hover);
    }
    if response.hovered() && !look.disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    let icon_color = if look.disabled {
        c.subtle
    } else if look.danger {
        c.danger
    } else if look.checked == Some(true) {
        c.text
    } else {
        c.muted
    };
    let icon = match look.checked {
        Some(true) => Some(Icon::Check),
        Some(false) => None,
        None => look.icon,
    };
    if let Some(icon) = icon {
        icons::paint(
            painter,
            icon,
            pos2(rect.left() + 10.0, rect.center().y - 9.0),
            18.0,
            icon_color,
        );
    }
    // Without an icon (a submenu's lengths) the label starts at the padding.
    let mut x = rect.left() + label_inset(icon.is_some() || look.checked.is_some());
    if let Some(swatch) = look.swatch {
        let center = pos2(x + SWATCH / 2.0, rect.center().y);
        roles::dot(painter, center, theme.role_color(swatch), &theme);
        x += SWATCH + 10.0;
    }
    match hint {
        Some(h) => {
            let top = rect.top() + 6.0;
            label.paint(painter, pos2(x, top));
            h.paint(painter, pos2(x, top + label.height()));
        }
        None => paint_mid(painter, &label, x, rect.center().y),
    }
    if let Some(aside) = look.aside {
        let aside = Block::single(ui, aside, text::META, c.muted);
        let x = rect.right() - 10.0 - aside.width();
        paint_mid(painter, &aside, x, rect.center().y);
    }
    if look.expanded.is_some() {
        icons::paint_turned(
            painter,
            Icon::Chevron,
            pos2(rect.right() - 10.0 - 16.0 + 4.0, rect.center().y - 8.0),
            16.0,
            c.muted,
            3,
        );
    }
    response
}

/// Wide enough for the longest entry (padding 10, icon 18, gap 10, label,
/// gap and chevron, padding 10), at least the popover's 180.
fn menu_width(ui: &Ui, entries: &[Entry]) -> f32 {
    let widest = entries
        .iter()
        .map(|e| match e {
            Entry::Leaf(leaf) => leaf_text_width(ui, leaf),
            Entry::Sub { label, hint, .. } => {
                let w = |s: &str, style| Block::single(ui, s, style, egui::Color32::WHITE).width();
                let text = hint.as_deref().map_or(w(label, text::UI), |h| {
                    w(label, text::UI).max(w(h, text::META))
                });
                label_inset(true) + text + 10.0 + 16.0 - 4.0
            }
        })
        .fold(0.0, f32::max);
    (widest + 10.0).ceil().max(180.0 - 18.0)
}

/// The least width of a menu with something over its entries.
const ABOVE: f32 = 280.0;

/// `.role-dot`.
const SWATCH: f32 = 10.0;

/// Where an entry's label starts: after the 18px icon column, or at the
/// padding when the entry has none.
fn label_inset(icon: bool) -> f32 {
    if icon { 38.0 } else { 10.0 }
}

fn leaves_width(ui: &Ui, leaves: &[Leaf]) -> f32 {
    let widest = leaves
        .iter()
        .map(|leaf| leaf_text_width(ui, leaf))
        .fold(0.0, f32::max);
    (widest + 10.0).ceil().max(180.0 - 18.0)
}

/// The entry's label and hint with what comes before them.
fn leaf_text_width(ui: &Ui, leaf: &Leaf) -> f32 {
    let w = |s: &str, style| Block::single(ui, s, style, egui::Color32::WHITE).width();
    match leaf {
        Leaf::Item {
            label, hint, icon, ..
        } => {
            let label = w(label, text::UI);
            let text = hint
                .as_deref()
                .map_or(label, |h| label.max(w(h, text::META)));
            label_inset(icon.is_some()) + text
        }
        Leaf::Radio { label, swatch, .. } => {
            let swatch = swatch.map_or(0.0, |_| SWATCH + 10.0);
            label_inset(true) + swatch + w(label, text::UI)
        }
        Leaf::Separator => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_client::SettingScope;

    fn outline(entries: &[Entry]) -> Vec<String> {
        let leaf = |l: &Leaf| match l {
            Leaf::Item { label, .. } => label.clone(),
            Leaf::Radio { label, checked, .. } => {
                format!("{} {label}", if *checked { "(•)" } else { "( )" })
            }
            Leaf::Separator => "—".into(),
        };
        entries
            .iter()
            .map(|e| match e {
                Entry::Leaf(l) => leaf(l),
                Entry::Sub {
                    label,
                    hint,
                    entries,
                    ..
                } => format!(
                    "{label}{} ▸ {}",
                    hint.as_ref().map(|h| format!(" · {h}")).unwrap_or_default(),
                    entries.iter().map(leaf).collect::<Vec<_>>().join(" | ")
                ),
            })
            .collect()
    }

    /// GEL-225: the DM button's menu and the quick switcher mark every
    /// conversation read; the notice's "Rückgängig" puts the positions
    /// from before back.
    #[test]
    fn everything_is_marked_read_and_undone() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, click, launcher, wait_for, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable as _;
        use serde_json::json;

        let _config = TempConfig::new("mark-everything-read");
        let row = |read: i64| {
            json!({
                "channel_id": ALLGEMEIN, "server_id": HOME,
                "read_message_id": null, "read_at": null, "read_order": read,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 3,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 3 - read, "mention_count": 0,
            })
        };
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(json!([row(1)]))),
            ("PUT", "/messages/read-all") if body.contains(r#""scope":"all""#) => {
                Some(Reply::json(json!([row(3)])))
            }
            ("PUT", "/messages/read-restore") => {
                let asked: serde_json::Value = serde_json::from_str(body).ok()?;
                let back = json!({"positions": [{"channel_id": ALLGEMEIN, "read_order": 1}]});
                (asked == back).then(|| Reply::json(json!([row(1)])))
            }
            _ => workspace(method, path),
        });
        let musik = "00000000-0000-4000-8000-0000000000c4";
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{musik}"));
        wait_for_label(&mut harness, "Direktnachrichten");
        let client = harness.state_mut().app().expect("the app").client().clone();
        let unread = || client.with_state(super::notify::anything_unread);
        wait_for(&mut harness, "the unread row", |_| unread());
        let count = |request: &str| api.seen.lock().iter().filter(|r| *r == request).count();

        harness.get_by_label("Direktnachrichten").click_secondary();
        wait_for_label(&mut harness, "Alles als gelesen markieren");
        click(&mut harness, "Alles als gelesen markieren");
        wait_for_label(&mut harness, "Alles als gelesen markiert");
        assert_eq!(count("PUT /messages/read-all"), 1);
        assert!(!unread());
        click(&mut harness, "Rückgängig");
        wait_for(&mut harness, "the positions back", |_| unread());
        assert_eq!(count("PUT /messages/read-restore"), 1);

        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
        wait_for_label(&mut harness, "Wechseln zu");
        click(&mut harness, "Alles als gelesen markieren");
        wait_for(&mut harness, "the second mark", |_| {
            count("PUT /messages/read-all") == 2
        });
        wait_for(&mut harness, "the switcher to close", |h| {
            h.query_by_label("Wechseln zu").is_none()
        });
    }

    /// A rail menu of a server previewed as a role (GEL-110) offers no
    /// invite and no leaving, also to its owner.
    #[test]
    fn a_previewed_server_offers_no_invite_and_no_leaving() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::app::{AppCtx, Nav, Session};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("preview-rail-menu");
        let api = FakeApi::start(true, |method: &str, path: &str, _: &str| {
            workspace(method, path)
        });
        let mut h = launcher(
            &api,
            &format!("/s/{HOME}/c/{}", crate::app::testkit::ALLGEMEIN),
        );
        wait_for_label(&mut h, "spiele");
        let app = h.state_mut().app().expect("the app");
        let (client, call) = (app.client().clone(), app.call().clone());
        let images = crate::images::Images::new(client.clone());
        let mut nav = Nav::new("/");
        let mut signed_in = Session::new();
        let mut toasts = crate::toasts::Toasts::default();
        let app = AppCtx {
            client: &client,
            call: &call,
            images: &images,
            nav: &mut nav,
            session: &mut signed_in,
            account_mail: None,
            toasts: &mut toasts,
            public_pages: None,
        };
        let home: Uuid = HOME.parse().expect("an id");
        let egui = egui::Context::default();
        let menu = |app: &AppCtx| {
            outline(&entries(
                &egui,
                app,
                &Owner::Server(home, "Wohnzimmer".into()),
            ))
        };

        let own = menu(&app);
        assert!(own.iter().any(|e| e == "Leute einladen"), "{own:?}");
        assert!(!own.iter().any(|e| e == "Server verlassen"), "{own:?}");

        client.start_preview(home, vec![]);
        let previewed = menu(&app);
        assert!(
            !previewed
                .iter()
                .any(|e| e == "Leute einladen" || e == "Server verlassen"),
            "{previewed:?}"
        );
        client.end_preview();
    }

    /// Design review F6 and F22 (GEL-512): a voice channel's mute and level
    /// are its chat's, in one submenu with the dialog, as the web's
    /// rowMenuEntries.test.ts says.
    #[test]
    fn a_voice_channels_chat_notifications_are_one_submenu() {
        let now = chrono::Utc::now();
        let sofa = Target {
            voice_chat: true,
            ..Target::channel(Uuid::from_u128(2), Uuid::from_u128(1), "Sofa".into())
        };
        let entries = notification_entries(
            &sofa,
            notify::Setting::default(),
            Some(notify::Follows::Server(NotificationLevel::All)),
            None,
            true,
            now,
        );
        assert_eq!(
            outline(&entries),
            [
                "Als gelesen markieren",
                "Chat-Benachrichtigungen ▸ (•) Wie der Server (Alle Nachrichten) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts | — | Chat stummschalten | — | Benachrichtigungseinstellungen…",
            ]
        );
        // Muted until it is lifted: the dialog has the timed mutes.
        let Entry::Sub { entries: sub, .. } = &entries[1] else {
            panic!("a submenu");
        };
        assert!(sub.iter().any(|l| matches!(
            l,
            Leaf::Item {
                act: Act::Mute(None),
                ..
            }
        )));
        let muted = notify::Setting {
            muted: true,
            ..Default::default()
        };
        assert!(
            outline(&notification_entries(&sofa, muted, None, None, true, now))[1]
                .contains("— | Chat-Stummschaltung aufheben | —")
        );
    }

    #[test]
    fn a_timed_mute_wakes_the_menu_by_the_minute() {
        use chrono::TimeZone;
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 11, 10, 18, 41, 15)
            .unwrap();
        let later = now + chrono::Duration::hours(1);
        assert_eq!(until_next_minute(now, later).as_secs(), 45);
        let soon = now + chrono::Duration::seconds(5);
        assert_eq!(until_next_minute(now, soon).as_secs(), 5);
    }

    /// `serverEntries` (rowMenuEntries.ts): invite for those who may; a
    /// separator and a red "Server verlassen" for all but the owner.
    #[test]
    fn a_server_offers_invite_and_leave() {
        let member = server_entries(false, true, None, None);
        assert_eq!(
            outline(&member),
            ["Leute einladen", "—", "Server verlassen"]
        );
        assert!(matches!(
            member.first(),
            Some(Entry::Leaf(Leaf::Item {
                icon: Some(Icon::Link),
                danger: false,
                act: Act::Invite,
                ..
            }))
        ));
        assert!(matches!(
            member.last(),
            Some(Entry::Leaf(Leaf::Item {
                icon: Some(Icon::ArrowRight),
                danger: true,
                act: Act::Leave,
                ..
            }))
        ));
        assert_eq!(
            outline(&server_entries(true, true, None, None)),
            ["Leute einladen"]
        );
        // GEL-327: without create_invites only leaving is left.
        assert_eq!(
            outline(&server_entries(false, false, None, None)),
            ["Server verlassen"]
        );
    }

    /// GEL-189: up and down the rail, greyed out at its ends.
    #[test]
    fn a_server_moves_along_the_rail() {
        let top = Moves {
            up: false,
            down: true,
        };
        let entries = server_entries(false, true, Some(top), None);
        assert_eq!(
            outline(&entries),
            [
                "Leute einladen",
                "Nach oben",
                "Nach unten",
                "—",
                "Server verlassen"
            ]
        );
        let greyed =
            |entry: &Entry| matches!(entry, Entry::Leaf(Leaf::Item { disabled: true, .. }));
        assert_eq!(
            entries.iter().map(greyed).collect::<Vec<_>>(),
            [false, true, false, false, false]
        );
    }

    /// GEL-192, as the web's rowMenuEntries.test.ts: into the rail's folders
    /// and out of them, and a folder's own menu.
    #[test]
    fn a_server_goes_into_folders_and_out() {
        let entries = |others: &[&str], inside| {
            let others = others.iter().map(|name| (Uuid::nil(), (*name).to_owned()));
            let choices = FolderChoices {
                others: others.collect(),
                inside,
            };
            outline(&server_entries(true, false, None, Some(choices)))
        };
        assert_eq!(
            entries(&[], false),
            ["Zu Ordner hinzufügen… ▸ Neuer Ordner"]
        );
        assert_eq!(
            entries(&["Spiele"], true),
            [
                "Zu Ordner hinzufügen… ▸ Spiele | — | Neuer Ordner",
                "Aus Ordner entfernen"
            ]
        );
    }

    #[test]
    fn a_folder_offers_its_moves_name_colour_and_ungrouping() {
        let moves = Moves {
            up: true,
            down: true,
        };
        let menu = outline(&folder_entries(moves, Some(RoleColor::Teal)));
        let [up, down, _, rename, color, _, ungroup] = menu.as_slice() else {
            panic!("{menu:?}");
        };
        assert_eq!(
            [up, down, rename, ungroup],
            ["Nach oben", "Nach unten", "Umbenennen", "Ordner auflösen"]
        );
        assert!(color.starts_with("Farbe ▸ ( ) "), "{color}");
        assert_eq!(color.matches("(•)").count(), 1, "{color}");
        assert!(
            outline(&folder_entries(moves, None))[4].ends_with("(•) Keine Farbe"),
            "the last one without a colour"
        );
    }

    /// The same entries as the web's rowMenuEntries.test.ts.
    #[test]
    fn entries_match_the_web() {
        let now = chrono::Utc::now();
        let server = Uuid::from_u128(1);
        let channel = Target::channel(Uuid::from_u128(2), server, "#spiele".into());
        let inherited = notify::Follows::Server(NotificationLevel::Mentions);
        assert_eq!(
            outline(&notification_entries(
                &channel,
                notify::Setting::default(),
                Some(inherited),
                None,
                true,
                now
            )),
            [
                "Als gelesen markieren",
                "Stummschalten ▸ 15 Minuten | 1 Stunde | 3 Stunden | 8 Stunden | 24 Stunden | 3 Tage | Bis ich es wieder einschalte",
                "Benachrichtigen bei · Wie der Server (Nur @Erwähnungen) ▸ (•) Wie der Server (Nur @Erwähnungen) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts",
                "Benachrichtigungseinstellungen…",
            ]
        );
        // GEL-203: a server follows its default; "all" of its own is a
        // choice apart from it.
        let home = Target::server(server, "Wohnzimmer");
        let default = Some(notify::Follows::Default(NotificationLevel::Mentions));
        assert_eq!(
            outline(&notification_entries(
                &home,
                notify::Setting::default(),
                default,
                None,
                true,
                now
            ))[2],
            "Benachrichtigen bei · Server-Standard: Nur @Erwähnungen ▸ (•) Server-Standard: Nur @Erwähnungen | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts"
        );
        let all = notify::Setting {
            level: Some(NotificationLevel::All),
            ..Default::default()
        };
        assert_eq!(
            outline(&notification_entries(&home, all, default, None, true, now))[2],
            "Benachrichtigen bei · Alle Nachrichten ▸ ( ) Server-Standard: Nur @Erwähnungen | (•) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts"
        );
        // A channel's own level is the hint, not the server's.
        let own = notify::Setting {
            level: Some(NotificationLevel::None),
            ..Default::default()
        };
        assert_eq!(
            outline(&notification_entries(
                &channel,
                own,
                Some(inherited),
                None,
                true,
                now
            ))[2],
            "Benachrichtigen bei · Nichts ▸ ( ) Wie der Server (Nur @Erwähnungen) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | (•) Nichts"
        );
        let dm = Target::dm(Uuid::from_u128(3), "Jonas".into());
        assert_eq!(
            outline(&notification_entries(
                &dm,
                notify::Setting::default(),
                None,
                None,
                true,
                now
            )),
            [
                "Als gelesen markieren",
                "Stummschalten ▸ 15 Minuten | 1 Stunde | 3 Stunden | 8 Stunden | 24 Stunden | 3 Tage | Bis ich es wieder einschalte",
                "Benachrichtigungseinstellungen…",
            ]
        );
        assert_eq!(
            outline(&notification_entries(
                &Target::all_dms(),
                notify::Setting::default(),
                None,
                None,
                true,
                now
            )),
            ["Alle Direktnachrichten als gelesen markieren"]
        );
    }

    /// GEL-282: a conversation offers "Anheften" or "Lösen" by its pin,
    /// and "Unterhaltung schließen" but for a message request.
    #[test]
    fn a_conversation_is_pinned_unpinned_and_closed() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let dm = |extra: serde_json::Value| {
            let mut dm = serde_json::json!({
                "id": Uuid::from_u128(3), "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": Uuid::from_u128(4), "name": "Jonas", "avatar_url": null},
            });
            dm.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value(dm).unwrap()
        };
        let open = dm(serde_json::json!({}));
        assert_eq!(
            outline(&dm_entries(&open)),
            ["—", "Anheften", "Unterhaltung schließen"]
        );
        let pinned = dm(serde_json::json!({"pinned_at": "2026-12-21T08:00:00Z"}));
        assert_eq!(
            outline(&dm_entries(&pinned)),
            ["—", "Lösen", "Unterhaltung schließen"]
        );
        let request = dm(serde_json::json!({"request": {"incoming": false, "remaining": 2}}));
        assert_eq!(outline(&dm_entries(&request)), ["—", "Anheften"]);
    }

    /// GEL-195: a menu's change says what it did once saved, and its
    /// "Rückgängig" saves the setting before it back: the level, and a
    /// timed mute with the end it had, not a new length.
    #[test]
    fn a_menu_change_is_confirmed_and_undone_to_what_was_before() {
        use chrono::TimeZone;
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 12, 17, 18, 0, 0)
            .unwrap();
        let server = Uuid::from_u128(1);
        let spiele = Target::channel(Uuid::from_u128(2), server, "#spiele".into());
        let before = notify::Setting {
            level: Some(NotificationLevel::Mentions),
            muted: true,
            until: Some(now + chrono::Duration::minutes(30)),
            voice: false,
            live: None,
            suppress_everyone: false,
        };
        let home = notify::Follows::Server(NotificationLevel::None);
        let confirm = |act| confirmation(act, &spiele, before, Some(home), None);
        let text = |act| match confirm(act) {
            Some(Notice::Undoable { text, .. }) => text,
            other => panic!("a notice with undo expected: {other:?}"),
        };
        assert_eq!(
            text(Act::Level(Some(NotificationLevel::All))),
            "Benachrichtigungen für #spiele: Alle Nachrichten"
        );
        assert_eq!(
            text(Act::Level(None)),
            "Benachrichtigungen für #spiele: Wie der Server (Nichts)"
        );
        assert_eq!(
            text(Act::Mute(Some(60))),
            "#spiele für 1 Stunde stummgeschaltet"
        );
        assert_eq!(
            text(Act::Mute(None)),
            "#spiele stummgeschaltet, bis du es aufhebst"
        );
        assert_eq!(text(Act::Unmute), "Stummschaltung für #spiele aufgehoben");
        // GEL-203: a server back on its default says which one.
        let wohnzimmer = Target::server(server, "Wohnzimmer");
        let Some(Notice::Undoable { text, .. }) = confirmation(
            Act::Level(None),
            &wohnzimmer,
            notify::Setting::default(),
            Some(notify::Follows::Default(NotificationLevel::Mentions)),
            None,
        ) else {
            panic!("a notice with undo expected");
        };
        assert_eq!(
            text,
            "Benachrichtigungen für Wohnzimmer: Server-Standard: Nur @Erwähnungen"
        );

        let Some(Notice::Undoable {
            undo: Undo::Notifications(saved),
            ..
        }) = confirm(Act::Level(None))
        else {
            panic!("a notice with undo expected");
        };
        assert_eq!((saved.scope, saved.id), (SettingScope::Channel, spiele.id));
        // Undone ten minutes later: the 20 minutes left of the old mute.
        let undo = notify::Setting::from(&saved).restore(now + chrono::Duration::minutes(10));
        assert_eq!(undo.level, Some(NotificationLevel::Mentions));
        assert!(undo.muted);
        assert_eq!(undo.mute_minutes, Some(20));
        assert_eq!(undo.voice, None, "the voice push stays as it is");
        // Its end has passed by then: back to no mute.
        let late = notify::Setting::from(&saved).restore(now + chrono::Duration::minutes(31));
        assert_eq!(
            (late.level, late.muted, late.mute_minutes),
            (Some(NotificationLevel::Mentions), false, None)
        );

        // Marking read says so with the positions it moved (GEL-225).
        assert_eq!(marked_read(&spiele), "#spiele als gelesen markiert");
        assert_eq!(
            marked_read(&Target::all_dms()),
            "Alle Direktnachrichten als gelesen markiert"
        );
        // Opening the dialog changes nothing.
        assert_eq!(confirm(Act::Settings), None);
    }

    /// Marking read waits for something unread, and then does nothing.
    #[test]
    fn mark_read_waits_for_something_unread() {
        let now = chrono::Utc::now();
        let dm = Target::dm(Uuid::from_u128(3), "Jonas".into());
        let read = |unread| {
            notification_entries(&dm, notify::Setting::default(), None, None, unread, now)
                .into_iter()
                .next()
        };
        let Some(Entry::Leaf(leaf @ Leaf::Item { disabled: true, .. })) = read(false) else {
            panic!("a disabled entry expected");
        };
        assert_eq!(leaf_act(&leaf), None);
        let Some(Entry::Leaf(
            leaf @ Leaf::Item {
                disabled: false, ..
            },
        )) = read(true)
        else {
            panic!("an entry expected");
        };
        assert_eq!(leaf_act(&leaf), Some(Act::MarkRead));
    }

    /// GEL-199, as the web's rowMenuEntries.test.ts: a channel whose server
    /// is muted offers to unmute the server in place of "Stummschalten",
    /// and once saved "Rückgängig" mutes the server again as it was. A
    /// channel muted itself keeps its own entry.
    #[test]
    fn a_channel_muted_through_its_server_offers_to_unmute_it() {
        let now = chrono::Utc::now();
        let server = Uuid::from_u128(1);
        let spiele = Target::channel(Uuid::from_u128(2), server, "#spiele".into());
        let follows = Some(notify::Follows::Server(NotificationLevel::Mentions));
        let muted = MutedAbove {
            scope: SettingScope::Server,
            id: server,
            name: "Wohnzimmer".into(),
            setting: notify::Setting {
                level: Some(NotificationLevel::Mentions),
                muted: true,
                until: None,
                ..Default::default()
            },
        };
        let entries = notification_entries(
            &spiele,
            notify::Setting::default(),
            follows,
            Some(&muted),
            true,
            now,
        );
        assert_eq!(outline(&entries)[1], "Server-Stummschaltung aufheben");
        let Entry::Leaf(Leaf::Item {
            hint, icon, act, ..
        }) = &entries[1]
        else {
            panic!("an entry expected");
        };
        assert_eq!(hint.as_deref(), Some("Stumm über Wohnzimmer"));
        assert_eq!(*icon, Some(Icon::BellOff));
        assert_eq!(*act, Act::UnmuteAbove);

        let Some(Notice::Undoable {
            text,
            undo: Undo::Notifications(before),
        }) = confirmation(
            Act::UnmuteAbove,
            &spiele,
            notify::Setting::default(),
            follows,
            Some(&muted),
        )
        else {
            panic!("a notice with undo expected");
        };
        assert_eq!(text, "Stummschaltung für Wohnzimmer aufgehoben");
        assert_eq!((before.scope, before.id), (SettingScope::Server, server));
        assert!(before.muted);
        assert_eq!(before.level, Some(NotificationLevel::Mentions));

        let own = notify::Setting {
            muted: true,
            ..Default::default()
        };
        assert_eq!(
            outline(&notification_entries(
                &spiele,
                own,
                follows,
                Some(&muted),
                true,
                now
            ))[1],
            "Stummschaltung aufheben"
        );
    }

    /// GEL-171, as the web's notificationActions.test.ts: a muted category
    /// silences its channels but those with a level of their own, and they
    /// follow its level; a muted server comes first.
    #[test]
    fn a_channel_in_a_muted_category_offers_to_unmute_it() {
        use crate::app::testkit::{HOME, workspace};
        let now = chrono::Utc::now();
        let id = |n: &str| -> Uuid {
            format!("00000000-0000-4000-8000-0000000000{n}")
                .parse()
                .expect("an id")
        };
        let (server, plaudern, spiele, musik) = (id("a0"), id("b3"), id("c3"), id("c4"));
        let detail = workspace("GET", &format!("/servers/{HOME}")).expect("a detail");
        let mut state = gelabber_client::State::default();
        state.server_details.insert(
            server,
            serde_json::from_value(detail.body).expect("a server"),
        );
        let row = |scope, id, level, muted| NotificationSetting {
            scope,
            id,
            level,
            muted,
            muted_until: None,
            voice: false,
            live: None,
            suppress_everyone: false,
        };
        state.notification_settings = vec![
            row(
                SettingScope::Category,
                plaudern,
                Some(NotificationLevel::Mentions),
                true,
            ),
            row(
                SettingScope::Channel,
                musik,
                Some(NotificationLevel::All),
                false,
            ),
        ];
        let spiele = Target::channel(spiele, server, "#spiele".into());
        let musik = Target::channel(musik, server, "#musik".into());
        let category = Target::category(plaudern, server, "Plaudern".into());
        let follows = notify::follows(&state, &spiele);
        assert_eq!(
            follows,
            Some(notify::Follows::Category(NotificationLevel::Mentions))
        );
        assert_eq!(
            notify::follows(&state, &category),
            Some(notify::Follows::Server(NotificationLevel::All))
        );
        let above = muted_above(&state, &spiele, now);
        let entries = notification_entries(
            &spiele,
            notify::Setting::default(),
            follows,
            above.as_ref(),
            true,
            now,
        );
        assert_eq!(
            outline(&entries)[1],
            "Stummschaltung der Kategorie aufheben"
        );
        let Entry::Leaf(Leaf::Item { hint, .. }) = &entries[1] else {
            panic!("an entry expected");
        };
        assert_eq!(hint.as_deref(), Some("Stumm über Plaudern"));
        assert!(outline(&entries)[2].contains("(•) Wie die Kategorie (Nur @Erwähnungen)"));
        assert!(muted_above(&state, &musik, now).is_none());

        state
            .notification_settings
            .push(row(SettingScope::Server, server, None, true));
        for target in [&spiele, &category] {
            let above = muted_above(&state, target, now).expect("the server");
            assert_eq!(above.scope, SettingScope::Server);
        }
    }

    /// A server's mute counts only while it holds.
    #[test]
    fn an_ended_server_mute_silences_nothing() {
        let now = chrono::Utc::now();
        let mut state = gelabber_client::State::default();
        let server = Uuid::from_u128(1);
        state.notification_settings.push(NotificationSetting {
            scope: SettingScope::Server,
            id: server,
            level: None,
            muted: true,
            muted_until: Some(now - chrono::Duration::minutes(1)),
            voice: false,
            live: None,
            suppress_everyone: false,
        });
        let spiele = Target::channel(Uuid::from_u128(2), server, "#spiele".into());
        assert!(muted_above(&state, &spiele, now).is_none());
        state.notification_settings[0].muted_until = Some(now + chrono::Duration::minutes(1));
        assert_eq!(
            muted_above(&state, &spiele, now).map(|m| m.id),
            Some(server)
        );
    }

    #[test]
    fn a_running_mute_ends_in_one_step() {
        let now = chrono::Utc::now();
        let muted = notify::Setting {
            muted: true,
            ..Default::default()
        };
        let dm = Target::dm(Uuid::from_u128(3), "Jonas".into());
        let entries = notification_entries(&dm, muted, None, None, true, now);
        let Entry::Leaf(Leaf::Item {
            label,
            hint,
            act,
            icon,
            ..
        }) = &entries[1]
        else {
            panic!("an entry expected");
        };
        assert_eq!(label, "Stummschaltung aufheben");
        assert_eq!(*icon, Some(Icon::BellOff));
        assert_eq!(hint.as_deref(), Some("Stumm, bis du es aufhebst"));
        assert_eq!(*act, Act::Unmute);
    }

    /// Umschalt+F10 on a row opens its menu with focus on the first entry;
    /// the arrows walk it, → opens a submenu, Esc closes the submenu first,
    /// then the menu, and focus is back on the row.
    #[test]
    fn the_keyboard_opens_walks_and_closes_the_menu() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, focused_label, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;
        let _config = TempConfig::new("shell-row-menu");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        for _ in 0..10 {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
        }
        assert_eq!(focused_label(&harness).as_deref(), Some("allgemein"));
        let mut seen = Vec::new();
        let mut press = |harness: &mut egui_kittest::Harness<'_, crate::setup::Launcher>,
                         row: Row,
                         n: usize| {
            shortcut_sheet::press(harness, row, n);
            harness.run_steps(3);
            seen.push(focused_label(harness).unwrap_or_default());
        };
        press(&mut harness, Row::EntryMenu, 0);
        press(&mut harness, Row::Entry, 1);
        press(&mut harness, Row::EntrySide, 1);
        press(&mut harness, Row::Entry, 1);
        press(&mut harness, Row::EntrySide, 0);
        press(&mut harness, Row::EntryEnds, 1);
        press(&mut harness, Row::Entry, 1);
        press(&mut harness, Row::Entry, 1);
        press(&mut harness, Row::EntrySide, 1);
        press(&mut harness, Row::Escape, 0);
        assert!(harness.query_by_label("15 Minuten").is_none());
        press(&mut harness, Row::Escape, 0);
        assert_eq!(
            seen,
            [
                "Als gelesen markieren",
                "Stummschalten",
                "15 Minuten",
                "1 Stunde",
                "Stummschalten",
                "Kanal löschen",
                "Als gelesen markieren",
                "Stummschalten",
                "15 Minuten",
                "Stummschalten",
                "allgemein",
            ]
        );
        assert!(harness.query_by_label("Kanal löschen").is_none());
        shortcut_sheet::press(&mut harness, Row::EntryMenuKey, 0);
        wait_for_label(&mut harness, "Kanal löschen");
    }

    /// An open menu that nothing happens in lets the app rest.
    #[test]
    fn an_open_menu_does_not_draw_frame_after_frame() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, focused_label, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        let _config = TempConfig::new("shell-row-menu-idle");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        for _ in 0..10 {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
        }
        assert_eq!(focused_label(&harness).as_deref(), Some("allgemein"));
        harness.key_press_modifiers(Modifiers::SHIFT, Key::F10);
        wait_for_label(&mut harness, "Kanal löschen");
        crate::app::testkit::wait_for(&mut harness, "the app to stop repainting", |h| {
            !h.ctx.has_requested_repaint()
        });
        assert!(is_open_for(&harness.ctx, ALLGEMEIN.parse().expect("id")));
    }

    /// A level keeps a timed mute's end; a server's "all" is its own
    /// choice (GEL-203).
    #[test]
    fn a_level_keeps_the_mute() {
        let now = chrono::Utc::now();
        let muted = notify::Setting {
            level: None,
            muted: true,
            until: Some(now + chrono::Duration::minutes(30)),
            voice: true,
            live: None,
            suppress_everyone: false,
        };
        let body = muted.with_level(None, now);
        assert_eq!(body.level, None);
        assert!(body.muted);
        assert_eq!(body.mute_minutes, Some(30));
        // A choice that is not about the voice push leaves it alone.
        assert_eq!(body.voice, None);
        // The voice push keeps level and mute.
        let body = muted.with_voice(false, now);
        assert_eq!((body.level, body.muted), (None, true));
        assert_eq!(body.mute_minutes, Some(30));
        assert_eq!(body.voice, Some(false));
        let body = notify::Setting::default().with_level(Some(NotificationLevel::All), now);
        assert_eq!(body.level, Some(NotificationLevel::All));
    }
}
