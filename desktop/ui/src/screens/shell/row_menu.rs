//! The app's one menu: of a channel, category, server, folder, conversation
//! or person, and of the own account. A right click opens it at the pointer,
//! Umschalt+F10 or the context-menu key at the row, a button under itself.
//! What is needed every day comes first; the rest lies in submenus, at most
//! one level down: "Benachrichtigungen", "Kanal verwalten", "Mehr". A length
//! ("Stumm für") unfolds where it stands. A voice channel's menu starts with
//! who is there and "Beitreten", the account's with the own status
//! (`user_panel`).
//! ↑/↓/Pos1/Ende walk a menu, → and ← open and close a submenu, Esc closes
//! the submenu first, then the menu, and focus goes back to the row. Where
//! no submenu fits beside the menu it takes the menu's place, "Zurück" above
//! it.

use std::sync::Arc;

use egui::{Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::rank::Direction;
use gelabber_client::{
    Category, Channel, ChannelKind, JoinsPause, ListRow, ModeDuration, Notice, NotificationLevel,
    NotificationSetting, Permission, PresenceMode, RailItem, Role, RoleColor, SettingScope, Undo,
};
use gelabber_i18n::{dms, notifications, servers, shell, voice};
use uuid::Uuid;

use super::call_status;
use super::common::{self, paint_mid};
use super::overlays::notify::{MutedAbove, muted_above};
use super::overlays::shortcut_sheet::{self, Row};
use super::overlays::{self, Target, notify};
use super::person_menu::{self, Person, Surface};
use super::personal_list::{self, Personal, PinMove};
use super::{rail, state, user_panel};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::chat::forum::menu::{self as post_menu, PostAct};
use crate::screens::server_settings::roles::{self, color_name};
use crate::text::{self, Block};
use crate::theme::{Theme, motion as times};
use crate::widgets::{
    Button, Popover, Presence, Switch, hairline_h, motion, popover, row_fill, set_keyboard_focus,
};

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
    /// The own account, at the user panel.
    Account,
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
            Owner::AllDms | Owner::Account => Uuid::nil(),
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
            | Owner::Post(_)
            | Owner::Account => None,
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
            Owner::Account => gelabber_i18n::settings::group_account().into(),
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
    owner: Owner,
    above: Option<Above>,
    /// The row (or its button) it hangs under.
    anchor: Rect,
    /// Where a right click opened it.
    pointer: Option<Pos2>,
    /// The keyboard opened it: it does not move.
    still: bool,
    /// What takes focus back when it closes.
    opener: Option<Id>,
    sub: Option<OpenSub>,
    fold: Option<Fold>,
    /// Where the menu and its submenu were drawn last.
    menu_rect: Option<Rect>,
    sub_rect: Option<Rect>,
    /// The controls above the entries.
    head: Vec<Id>,
}

#[derive(Clone, Copy, Debug)]
struct OpenSub {
    /// The entry it belongs to.
    index: usize,
    /// The focus goes into it.
    focus: bool,
    /// It takes the menu's place, for want of room beside it.
    inside: bool,
}

/// Opens `owner`'s menu under `anchor`, or where the pointer is when a right
/// click asked for it; `opener` gets the focus back.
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
    let pointer = ctx.input(|i| {
        let clicked = i.pointer.secondary_clicked();
        i.pointer.interact_pos().filter(|_| clicked)
    });
    let still = pointer.is_none() && crate::widgets::keyboard_focus(ctx);
    state::with(ctx, |s| {
        s.row_menu = Some(Open {
            owner,
            above,
            anchor,
            pointer,
            still,
            opener,
            sub: None,
            fold: None,
            menu_rect: None,
            sub_rect: None,
            head: Vec::new(),
        });
    });
    ctx.request_repaint();
}

/// A press on the button `opener`: opens its menu, or closes it.
pub fn toggle(ctx: &egui::Context, owner: Owner, anchor: Rect, opener: Id) {
    if is_open_from(ctx, opener) {
        state::with(ctx, |s| s.row_menu = None);
    } else {
        open(ctx, owner, anchor, Some(opener));
    }
}

/// Whether the open menu is the button `opener`'s.
pub fn is_open_from(ctx: &egui::Context, opener: Id) -> bool {
    state::with(ctx, |s| {
        let menu = s.row_menu.as_ref();
        menu.is_some_and(|m| m.opener == Some(opener) && m.pointer.is_none())
    })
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
pub(super) enum Act {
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
    /// What waits on a server: requests to join, flags, a running pause.
    JoinRequests,
    Flags,
    ResumeJoins,
    NewChannel,
    NewCategory,
    NewEvent,
    HideMuted(bool),
    AvatarsOnly(bool),
    ServerProfile,
    ChooseRoles,
    Rules,
    ServerSettings,
    ServerMembers,
    ReportServer,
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
    CallDm,
    CloseDm,
    /// A group's "Gruppe verlassen" (GEL-311), after a question.
    LeaveGroup,
    /// The person menu's (GEL-313).
    Person(person_menu::Act),
    /// A post's (GEL-272).
    Post(PostAct),
    /// The own presence, for how long.
    Presence(PresenceMode, ModeDuration),
    /// The account menu's.
    Account(user_panel::Act),
}

impl Act {
    /// A switch: the menu stays open to show it.
    fn stays(self) -> bool {
        matches!(self, Self::HideMuted(_) | Self::AvatarsOnly(_))
    }
}

/// A length to choose, unfolded under its entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fold {
    Mute,
    Folder,
    Presence(PresenceMode),
}

#[derive(Clone, Debug)]
pub(super) enum Entry {
    Item(Item),
    Radio {
        label: String,
        checked: bool,
        /// A dot in this colour before the label.
        swatch: Option<RoleColor>,
        act: Act,
    },
    /// As `Radio`, with what an [`Item`] has.
    Choice {
        item: Item,
        checked: bool,
    },
    Switch {
        label: &'static str,
        on: bool,
        act: Act,
    },
    Fold {
        key: Fold,
        /// Its [`Item::checked`] says whether what it leads to holds.
        item: Item,
        checked: Option<bool>,
        entries: Vec<Entry>,
    },
    Sub {
        item: Item,
        entries: Vec<Entry>,
    },
    Separator,
}

#[derive(Clone, Debug)]
pub(super) struct Item {
    label: String,
    icon: Option<Icon>,
    presence: Option<Presence>,
    /// A second line: how long a mute still holds.
    hint: Option<String>,
    /// Muted at the end of the line: a count, what is set.
    aside: Option<String>,
    danger: bool,
    /// Dimmed and does nothing (nothing unread to mark read).
    disabled: bool,
    /// Leaves the app for the browser, which is read out (GEL-270).
    outside: bool,
    act: Act,
}

impl Item {
    pub(super) fn new(label: impl Into<String>, icon: impl Into<Option<Icon>>, act: Act) -> Self {
        Self {
            label: label.into(),
            icon: icon.into(),
            presence: None,
            hint: None,
            aside: None,
            danger: false,
            disabled: false,
            outside: false,
            act,
        }
    }

    /// It opens the system browser.
    pub(super) fn outside(self) -> Self {
        Self {
            outside: true,
            ..self
        }
    }

    pub(super) fn presence(self, dot: Presence) -> Self {
        Self {
            presence: Some(dot),
            ..self
        }
    }

    pub(super) fn hint(self, hint: Option<String>) -> Self {
        Self { hint, ..self }
    }

    pub(super) fn aside(self, aside: Option<String>) -> Self {
        Self { aside, ..self }
    }

    pub(super) fn disabled(self, disabled: bool) -> Self {
        Self { disabled, ..self }
    }

    fn danger(self) -> Self {
        Self {
            danger: true,
            ..self
        }
    }

    pub(super) fn entry(self) -> Entry {
        Entry::Item(self)
    }

    /// An entry that is the one chosen or not.
    pub(super) fn checked(self, checked: bool) -> Entry {
        Entry::Choice {
            item: self,
            checked,
        }
    }

    /// An entry that opens `entries`; what it does by itself is nothing.
    pub(super) fn sub(self, entries: Vec<Entry>) -> Entry {
        Entry::Sub {
            item: self,
            entries,
        }
    }
}

fn item(label: &str, icon: Icon, act: Act) -> Entry {
    Item::new(label, icon, act).entry()
}

/// A submenu under `label`.
pub(super) fn sub(label: &str, icon: Icon, entries: Vec<Entry>) -> Entry {
    // A submenu's own act is never asked for.
    Item::new(label, icon, Act::Settings).sub(entries)
}

/// Joins `groups` with a line between those that hold something.
pub(super) fn grouped(groups: impl IntoIterator<Item = Vec<Entry>>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for group in groups {
        if !out.is_empty() && !group.is_empty() {
            out.push(Entry::Separator);
        }
        out.extend(group);
    }
    out
}

/// The entries with their numbers in the menu, those folded away numbered
/// but only `shown` if they are: an entry keeps its number as something
/// above it unfolds.
fn numbered(entries: &[Entry], fold: Option<Fold>) -> Vec<(usize, &Entry, bool)> {
    let mut out = Vec::new();
    for entry in entries {
        out.push((out.len(), entry, true));
        if let Entry::Fold { key, entries, .. } = entry {
            for entry in entries {
                out.push((out.len(), entry, fold == Some(*key)));
            }
        }
    }
    out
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

/// "Nach oben" and "Nach unten".
fn move_entries(Moves { up, down }: Moves) -> Vec<Entry> {
    let step = |label, icon, direction, possible: bool| {
        let item = Item::new(label, icon, Act::Move(direction));
        item.disabled(!possible).entry()
    };
    vec![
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

/// `folderChoices`: the folders unfold under "Zu Ordner hinzufügen".
fn folder_choices(choices: FolderChoices) -> Vec<Entry> {
    let others = choices.others.into_iter();
    let mut folders: Vec<Entry> = others
        .map(|(id, label)| Item::new(label, Icon::Folder, Act::AddToFolder(id)).entry())
        .collect();
    folders.push(item(shell::rail_folder_new(), Icon::Plus, Act::NewFolder));
    let mut entries = vec![Entry::Fold {
        key: Fold::Folder,
        item: Item::new(shell::rail_folder_add_to(), Icon::Folder, Act::NewFolder),
        checked: None,
        entries: folders,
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
    let colors = RoleColor::ALL.map(|color| Entry::Radio {
        label: color_name(color).to_owned(),
        checked: color == chosen,
        swatch: Some(color),
        act: Act::FolderColor(color),
    });
    grouped([
        vec![
            item(shell::rail_folder_rename(), Icon::Pencil, Act::RenameFolder),
            sub(shell::rail_folder_color(), Icon::Folder, colors.into()),
        ],
        move_entries(moves),
        vec![item(
            shell::rail_folder_ungroup(),
            Icon::Close,
            Act::Ungroup,
        )],
    ])
}

/// What a server's menu depends on.
#[derive(Default)]
struct ServerFacts {
    owner: bool,
    invites: bool,
    /// May create channels and categories.
    creates: bool,
    /// There is a voice channel an event could be in.
    events: bool,
    settings: bool,
    /// A preview of the server as a role (GEL-110): it changes nothing.
    preview: bool,
    hide_muted: bool,
    avatars_only: bool,
    chooses: bool,
    rules: bool,
    /// What waits there: requests to join, open flags, a running pause.
    requests: u64,
    flags: u64,
    paused: bool,
}

/// What waits on the server, above everything else.
fn waiting_entries(facts: &ServerFacts) -> Vec<Entry> {
    let mut out = Vec::new();
    if facts.requests > 0 {
        let label = gelabber_i18n::servers::overview_join_requests_waiting(facts.requests);
        out.push(item(&label, Icon::UserPlus, Act::JoinRequests));
    }
    if facts.flags > 0 {
        let label = gelabber_i18n::server_settings::flags_count(facts.flags);
        out.push(item(&label, Icon::Flag, Act::Flags));
    }
    if facts.paused {
        let label = shell::server_menu_resume_joins();
        out.push(item(label, Icon::Lock, Act::ResumeJoins));
    }
    out
}

/// A server's menu, the same from its name and from the rail: what waits,
/// inviting and creating, its `notifications` and how it shows, its
/// settings, and leaving it.
fn server_entries(
    facts: &ServerFacts,
    notifications: Vec<Entry>,
    moves: Moves,
    folders: Option<FolderChoices>,
) -> Vec<Entry> {
    let mut start = Vec::new();
    if facts.invites && !facts.preview {
        start.push(item(shell::server_menu_invite(), Icon::Link, Act::Invite));
    }
    if facts.creates {
        let mut new = vec![
            item(shell::server_menu_channel(), Icon::Hash, Act::NewChannel),
            item(
                shell::server_menu_category(),
                Icon::Folder,
                Act::NewCategory,
            ),
        ];
        if facts.events && !facts.preview {
            new.push(item(shell::server_menu_event(), Icon::Clock, Act::NewEvent));
        }
        start.push(sub(shell::server_menu_new(), Icon::Plus, new));
    }
    let mut own = notifications;
    own.push(sub(
        shell::server_menu_view(),
        Icon::Eye,
        vec![
            Entry::Switch {
                label: shell::server_menu_hide_muted(),
                on: facts.hide_muted,
                act: Act::HideMuted(!facts.hide_muted),
            },
            Entry::Switch {
                label: shell::server_menu_avatars_only(),
                on: facts.avatars_only,
                act: Act::AvatarsOnly(!facts.avatars_only),
            },
        ],
    ));
    if !facts.preview {
        own.push(item(
            shell::server_menu_profile(),
            Icon::Pencil,
            Act::ServerProfile,
        ));
    }
    let mut about = Vec::new();
    if facts.chooses {
        about.push(item(
            servers::role_choice_title(),
            Icon::Check,
            Act::ChooseRoles,
        ));
    }
    if facts.rules {
        about.push(item(servers::rules_label(), Icon::File, Act::Rules));
    }
    let mut place = Vec::new();
    if !facts.preview {
        place = move_entries(moves);
        place.extend(folders.into_iter().flat_map(folder_choices));
    }
    let mut report = Vec::new();
    if !facts.owner && !facts.preview {
        let label = shell::server_menu_report();
        report.push(item(label, Icon::Warning, Act::ReportServer));
    }
    let mut end = vec![if facts.settings {
        item(
            shell::server_menu_settings(),
            Icon::Gear,
            Act::ServerSettings,
        )
    } else {
        item(
            shell::server_menu_members(),
            Icon::Users,
            Act::ServerMembers,
        )
    }];
    let more = grouped([about, place, report]);
    if !more.is_empty() {
        end.push(sub(shell::row_menu_more(), Icon::More, more));
    }
    let mut leave = Vec::new();
    if !facts.owner && !facts.preview {
        let item = Item::new(shell::server_menu_leave(), Icon::ArrowRight, Act::Leave);
        leave.push(item.danger().entry());
    }
    grouped([waiting_entries(facts), start, own, end, leave])
}

fn server_facts(ctx: &egui::Context, app: &AppCtx, id: Uuid) -> ServerFacts {
    let now = app.client.http().server_now();
    let chooses = super::role_choice::offered(app, id);
    let moderates = app
        .client
        .with_state(|s| s.server(id).is_some_and(|me| me.moderates_flags()));
    if moderates {
        app.client.load_flag_count(id);
    }
    app.client.with_state(|s| {
        let account = s.me().map(|me| me.id).unwrap_or_default();
        let options = personal_list::options(ctx, account, id);
        let me = s.server(id);
        let can = |permission| me.is_some_and(|me| me.can(permission));
        let detail = s.detail(id);
        let voice = |d: &gelabber_client::ServerDetail| {
            d.channels.iter().any(|c| c.kind == ChannelKind::Voice)
        };
        let flags = s.flags.get(&id).filter(|_| moderates);
        ServerFacts {
            owner: me.is_some_and(|me| me.role == Role::Owner),
            invites: me.is_some_and(|me| me.may_invite()),
            creates: detail.is_some() && can(Permission::ManageChannels),
            events: detail.is_some_and(voice),
            settings: can(Permission::ManageServer),
            preview: s.previewing(id),
            hide_muted: options.hide_muted,
            avatars_only: options.avatars_only,
            chooses,
            rules: detail.is_some_and(|d| d.rules.is_some()),
            requests: s.open_join_requests(id),
            flags: flags.map_or(0, |f| f.pending.max(0) as u64),
            paused: !s.previewing(id)
                && s.raw_server(id)
                    .is_some_and(|me| JoinsPause::running(me.joins_pause, now).is_some()),
        }
    })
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

/// What a menu offers about the notifications of `target` with `own` and
/// what it `follows` without a level of its own: marking read, which waits
/// for something `unread`, and "Benachrichtigungen" with the levels, muting
/// and the dialog with the rest. While the server or category `above` it is
/// muted it offers to unmute that.
fn notification_entries(
    target: &Target,
    own: notify::Setting,
    follows: Option<notify::Follows>,
    above: Option<&MutedAbove>,
    unread: bool,
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<Entry> {
    let read = |label| {
        let item = Item::new(label, Icon::CheckCheck, Act::MarkRead);
        item.disabled(!unread).entry()
    };
    if target.all_dms {
        return vec![read(shell::row_menu_mark_all_dms_read())];
    }
    // A conversation has no level of its own: every message is for you.
    let levels = if target.dm {
        Vec::new()
    } else {
        levels(own, follows)
    };
    // Where muting stands: how it ends, or for how long it could hold.
    let (mute, muted) = if own.is_muted(now) {
        let line = notify::muted_line(own.until);
        let item = Item::new(shell::row_menu_unmute(), Icon::Bell, Act::Unmute);
        (item.hint(Some(line.clone())).entry(), Some(line))
    } else if let Some(above) = above {
        // Muting this too would change nothing you notice.
        let label = if above.scope == SettingScope::Category {
            shell::row_menu_unmute_category()
        } else {
            shell::row_menu_unmute_server()
        };
        let line = shell::row_menu_muted_through(&above.name);
        (item(label, Icon::Bell, Act::UnmuteAbove), Some(line))
    } else {
        let lengths = notify::MUTES
            .iter()
            .map(|(label, minutes)| Item::new(label(), None, Act::Mute(*minutes)).entry());
        let fold = Entry::Fold {
            key: Fold::Mute,
            item: Item::new(shell::row_menu_mute_for(), Icon::BellOff, Act::Mute(None)),
            checked: None,
            entries: lengths.collect(),
        };
        (fold, None)
    };
    let more = item(shell::row_menu_more(), Icon::Gear, Act::Settings);
    let icon = if muted.is_some() {
        Icon::BellOff
    } else {
        Icon::Bell
    };
    let own = Item::new(shell::row_menu_notifications(), icon, Act::Settings);
    vec![
        read(shell::row_menu_mark_read()),
        own.hint(muted).sub(grouped([levels, vec![mute, more]])),
    ]
}

/// The level choices (`levelEntries`): what the target follows where it
/// follows something, then each level.
fn levels(own: notify::Setting, follows: Option<notify::Follows>) -> Vec<Entry> {
    let mut levels = Vec::new();
    if let Some(follows) = follows {
        levels.push(Entry::Radio {
            label: follows.label(),
            checked: own.level.is_none(),
            swatch: None,
            act: Act::Level(None),
        });
    }
    for (level, label) in notify::LEVELS {
        levels.push(Entry::Radio {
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

/// Every entry of `owner`'s menu.
fn entries(ctx: &egui::Context, app: &AppCtx, owner: &Owner) -> Vec<Entry> {
    let now = app.client.http().server_now();
    let notifications = owner.target().map_or_else(Vec::new, |target| {
        let (own, follows, above, unread) = app.client.with_state(|s| {
            (
                notify::setting_of(s, target.scope, target.id),
                notify::follows(s, &target),
                muted_above(s, &target, now),
                notify::has_unread(s, &target),
            )
        });
        notification_entries(&target, own, follows, above.as_ref(), unread, now)
    });
    let manages = |server: Uuid| {
        app.client.with_state(|s| {
            s.server(server)
                .is_some_and(|me| me.can(Permission::ManageChannels))
        })
    };
    match owner {
        Owner::AllDms => {
            let unread = app.client.with_state(notify::anything_unread);
            let label = shell::mark_everything_read();
            let all = Item::new(label, Icon::CheckCheck, Act::MarkEverythingRead);
            let mut out = notifications;
            out.push(all.disabled(!unread).entry());
            out
        }
        Owner::Channel(server, ch) => {
            channel_entries(ctx, app, *server, ch, notifications, manages(*server))
        }
        Owner::Category(server, cat) => {
            let mut out = vec![notifications];
            if manages(*server) {
                let moves = list_moves(app.client, *server, ListRow::Category(cat.id), &[]);
                let manage = grouped([
                    vec![item(
                        shell::row_menu_edit(),
                        Icon::Pencil,
                        Act::RenameCategory,
                    )],
                    moves.map_or_else(Vec::new, move_entries),
                    vec![delete(Act::DeleteCategory)],
                ]);
                out.push(vec![
                    item(
                        shell::row_menu_create_channel_here(),
                        Icon::Plus,
                        Act::AddChannel,
                    ),
                    sub(shell::row_menu_manage_category(), Icon::Gear, manage),
                ]);
            }
            grouped(out)
        }
        Owner::Server(id, _) => {
            let facts = server_facts(ctx, app, *id);
            let moves = rail_moves(app.client, *id);
            server_entries(&facts, notifications, moves, rail_folders(app.client, *id))
        }
        // No entries close the menu of a folder that is gone.
        Owner::RailFolder(id, _) => app
            .client
            .with_state(|s| Some(s.rail_layout().folder(*id)?.0.role_color()))
            .map_or_else(Vec::new, |color| {
                folder_entries(rail_moves(app.client, *id), color)
            }),
        // No entries close the menu: it does not outlast the Live.
        Owner::Live {
            server,
            channel,
            user,
            ..
        } => crate::screens::voice::hint::watch_offer(app, *server, *channel, *user).map_or_else(
            Vec::new,
            |label| {
                let profile = crate::screens::voice::session::profile_label(app, *server, *channel);
                vec![
                    item(label, Icon::Eye, Act::Watch),
                    item(profile, Icon::Users, Act::Profile),
                ]
            },
        ),
        Owner::Person(person) => person_entries(person_menu::entries(ctx, app, person)),
        Owner::Post(post) => post_entries(ctx, app, *post),
        Owner::Dm(id, _) | Owner::RailDm(id, _) => {
            conversation_entries(ctx, app, *id, notifications)
        }
        // `listingMenuActions`: "Melden" always, also to members, and
        // "Anfrage zurückziehen" while a request waits.
        Owner::Listing(_, _, pending) => {
            use gelabber_i18n::discovery;
            let mut out = vec![item(discovery::actions_report(), Icon::Flag, Act::Report)];
            if *pending {
                let label = discovery::actions_withdraw();
                out.push(item(label, Icon::Close, Act::Withdraw));
            }
            out
        }
        Owner::Account => user_panel::entries(ctx, app),
    }
}

fn delete(act: Act) -> Entry {
    Item::new(shell::row_menu_delete(), Icon::Trash, act)
        .danger()
        .entry()
}

/// A channel's menu; `manage` whether the user manages channels.
fn channel_entries(
    ctx: &egui::Context,
    app: &AppCtx,
    server: Uuid,
    ch: &Channel,
    notifications: Vec<Entry>,
    manage: bool,
) -> Vec<Entry> {
    // The list as the user has it.
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    let personal = detail.map(|detail| Personal::of(ctx, app, &detail));
    let mut every_day = notifications;
    let mut pinned = false;
    if let Some(personal) = &personal {
        pinned = personal.pinned.contains(&ch.id);
        let label = if pinned {
            dms::row_unpin()
        } else {
            dms::row_pin()
        };
        every_day.push(item(label, Icon::Pin, Act::PinChannel));
        if pinned {
            let way = |direction| PinMove::step(&personal.pinned, ch.id, direction).is_some();
            let moves = Moves {
                up: way(Direction::Up),
                down: way(Direction::Down),
            };
            every_day.push(sub(
                shell::row_menu_move(),
                Icon::ArrowDown,
                move_entries(moves),
            ));
        }
    }
    every_day.push(item(
        gelabber_i18n::chat::place_link_copy(),
        Icon::Link,
        Act::CopyLink,
    ));
    let mut room = Vec::new();
    if ch.kind == ChannelKind::Voice {
        room.push(item(
            shell::row_menu_open_channel(),
            Icon::ArrowRight,
            Act::OpenChannel,
        ));
        let rights = app.client.with_state(|s| s.status_rights(server, ch.id));
        if rights.set {
            room.push(item(voice::call_status_set(), Icon::Smile, Act::SetStatus));
        }
        if rights.clear {
            room.push(item(
                voice::call_status_clear(),
                Icon::Close,
                Act::ClearStatus,
            ));
        }
    }
    let mut end = Vec::new();
    if manage {
        // A pinned channel moves among the pinned ones.
        let shared = personal.filter(|_| !pinned);
        let row = ListRow::Channel(ch.id);
        let moves = shared.and_then(|p| list_moves(app.client, server, row, &p.unseen));
        let manage = grouped([
            vec![
                item(shell::row_menu_edit(), Icon::Pencil, Act::EditChannel),
                item(
                    shell::row_menu_duplicate(),
                    Icon::Copy,
                    Act::DuplicateChannel,
                ),
            ],
            moves.map_or_else(Vec::new, move_entries),
            vec![delete(Act::DeleteChannel)],
        ]);
        end.push(sub(shell::row_menu_manage_channel(), Icon::Gear, manage));
    }
    room.append(&mut end);
    grouped([every_day, room])
}

/// A conversation's menu: the person, their call, its notifications, its
/// place in the list, and the rest of what can be done to the person under
/// "Mehr". A message request is declined, not closed; a group (GEL-311) is
/// only left.
fn conversation_entries(
    ctx: &egui::Context,
    app: &AppCtx,
    id: Uuid,
    notifications: Vec<Entry>,
) -> Vec<Entry> {
    use gelabber_client::Conversation;
    let person = dm_person(app, id).map(|person| person_menu::entries(ctx, app, &person));
    let of_person = person.unwrap_or_default();
    let (profile, more): (Vec<_>, Vec<_>) = of_person
        .into_iter()
        .partition(|entry| *entry == person_menu::Entry::Act(person_menu::Act::Profile));
    let conversation = app
        .client
        .with_state(|s| s.dms.iter().find(|d| d.id() == id).cloned());
    let mut talk = person_leaves(profile);
    if app.client.with_state(|s| s.callable(id)) {
        talk.push(item(voice::call_start(), Icon::Phone, Act::CallDm));
    }
    let mut place = conversation.as_ref().map_or_else(Vec::new, place_entries);
    let mut leave = Vec::new();
    if let Some(Conversation::Group(_)) = conversation {
        let item = Item::new(dms::group_leave(), Icon::ArrowRight, Act::LeaveGroup);
        leave.push(item.danger().entry());
    }
    if !more.is_empty() {
        let more = person_leaves(more);
        place.push(sub(shell::row_menu_more(), Icon::More, more));
    }
    grouped([talk, notifications, place, leave])
}

/// Pinning `conversation` or not, and closing it.
fn place_entries(conversation: &gelabber_client::Conversation) -> Vec<Entry> {
    use gelabber_client::Conversation;
    let pinned = conversation.pinned_at().is_some();
    let label = if pinned {
        dms::row_unpin()
    } else {
        dms::row_pin()
    };
    let mut place = vec![item(label, Icon::Pin, Act::PinDm(!pinned))];
    if matches!(conversation, Conversation::Dm(dm) if dm.request.is_none()) {
        place.push(item(dms::row_close(), Icon::Close, Act::CloseDm));
    }
    place
}

/// The person menu: what is done every day, the rest under "Mehr", and what
/// their server's moderators may under "Moderieren".
fn person_entries(entries: Vec<person_menu::Entry>) -> Vec<Entry> {
    let mut parts = entries.split(|entry| *entry == person_menu::Entry::Separator);
    let own = parts.next().unwrap_or_default().to_vec();
    let moderation: Vec<_> = parts.flatten().copied().collect();
    let (rare, often): (Vec<_>, Vec<_>) = own
        .into_iter()
        .partition(|entry| matches!(entry, person_menu::Entry::Act(act) if act.rare()));
    let mut end = Vec::new();
    if !rare.is_empty() {
        end.push(sub(shell::row_menu_more(), Icon::More, person_leaves(rare)));
    }
    if !moderation.is_empty() {
        end.push(sub(
            shell::row_menu_moderate(),
            Icon::Flag,
            person_leaves(moderation),
        ));
    }
    grouped([person_leaves(often), end])
}

/// The person menu's entries as the menu's own.
fn person_leaves(entries: Vec<person_menu::Entry>) -> Vec<Entry> {
    let own = |entry| match entry {
        person_menu::Entry::Act(act) => {
            let item = Item::new(act.label(), act.icon(), Act::Person(act));
            if act.danger() {
                item.danger().entry()
            } else {
                item.entry()
            }
        }
        person_menu::Entry::Separator => Entry::Separator,
    };
    entries.into_iter().map(own).collect()
}

/// A post's entries as the menu's own.
fn post_entries(ctx: &egui::Context, app: &AppCtx, post: Uuid) -> Vec<Entry> {
    let own = |entry| match entry {
        post_menu::Entry::Separator => Entry::Separator,
        post_menu::Entry::Act {
            act,
            label,
            icon,
            disabled,
        } => {
            let item = Item::new(label, icon, Act::Post(act)).disabled(disabled);
            if act == PostAct::Delete {
                item.danger().entry()
            } else {
                item.entry()
            }
        }
    };
    let entries = post_menu::entries(ctx, app, post);
    entries.into_iter().map(own).collect()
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

/// Above the entries of a submenu that took its menu's place: "Zurück".
const BACK: usize = 1000;

/// The entries of a level the arrows walk, by their numbers.
fn focusable(entries: &[Entry], fold: Option<Fold>) -> Vec<usize> {
    numbered(entries, fold)
        .into_iter()
        .filter(|(_, entry, shown)| *shown && !matches!(entry, Entry::Separator))
        .map(|(index, ..)| index)
        .collect()
}

/// ↑/↓/Pos1/Ende within one level (focus wraps), when focus is on one of
/// its entries; the arrows are the menu's, not egui's spatial moves.
pub(crate) fn walk(ui: &Ui, level: usize, indices: &[usize]) {
    let ids: Vec<Id> = indices.iter().map(|i| item_id(level, *i)).collect();
    walk_ids(ui, &ids);
}

fn walk_ids(ui: &Ui, ids: &[Id]) {
    let focused = ui.memory(|m| m.focused());
    let Some(at) = ids.iter().position(|id| focused == Some(*id)) else {
        return;
    };
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            ids[at],
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    let n = ids.len();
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
        ui.memory_mut(|m| m.request_focus(ids[next]));
        set_keyboard_focus(ui.ctx(), true);
    }
}

/// What a frame of the menu asks for.
#[derive(Clone, Copy)]
enum Pick {
    Act(Act),
    /// Open (focus into it) or close a submenu.
    OpenSub(usize, bool),
    CloseSub,
    /// Unfold a length, or fold it.
    Fold(Option<Fold>),
}

/// What stands above the entries.
enum Head {
    /// Who is in a voice channel, and "Beitreten" for who may join it.
    Room { people: Vec<Face>, joins: bool },
    /// The own account with its status.
    Account,
}

struct Face {
    id: Uuid,
    name: String,
    url: Option<String>,
}

fn head(app: &AppCtx, owner: &Owner) -> Option<Head> {
    match owner {
        Owner::Channel(server, ch) if ch.kind == ChannelKind::Voice => {
            let call = app.call.state();
            let people: Vec<Face> = app.client.with_state(|s| {
                let seats =
                    crate::screens::voice::session::occupants(s, &call, *server, ch.id, false);
                let detail = s.detail(*server);
                let face = |id: Uuid| {
                    let member = detail.and_then(|d| d.members.iter().find(|m| m.user_id == id));
                    Face {
                        id,
                        name: member.map_or(shell::someone().to_owned(), |m| {
                            s.shown_member(m).name.to_owned()
                        }),
                        url: member.and_then(|m| m.server_avatar()).map(str::to_owned),
                    }
                };
                seats.into_iter().map(|(id, _)| face(id)).collect()
            });
            let joins = super::channel_sidebar::offers_join(app, *server, ch);
            (joins || !people.is_empty()).then_some(Head::Room { people, joins })
        }
        Owner::Account => Some(Head::Account),
        _ => None,
    }
}

/// The room of a voice channel's menu: the first faces, how many they are,
/// and "Beitreten" as wide as the menu. Returns the button.
fn room_head(
    ui: &mut Ui,
    app: &AppCtx,
    people: &[Face],
    joins: bool,
    width: f32,
) -> Option<egui::Response> {
    const FACE: f32 = 26.0;
    const STEP: f32 = 20.0;
    const FACES: usize = 5;
    let theme = Theme::of(ui.ctx());
    if !people.is_empty() {
        let (row, response) = ui.allocate_exact_size(vec2(width, FACE + 8.0), Sense::hover());
        let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
        let count = shell::row_menu_in_room(people.len() as u64);
        let said = format!("{count}: {}", names.join(", "));
        crate::widgets::announce(&response, egui::Role::Label, &said);
        let mut x = row.left() + 6.0;
        for person in people.iter().take(FACES) {
            let rect = Rect::from_min_size(pos2(x, row.top() + 2.0), Vec2::splat(FACE));
            let center = rect.center();
            ui.painter()
                .circle_filled(center, FACE / 2.0 + 2.0, theme.c.elevated);
            common::avatar(
                ui,
                app.images,
                rect,
                Some(person.id),
                &person.name,
                person.url.as_deref(),
                11.0,
                1.0,
                theme.c.elevated,
            );
            x += STEP;
        }
        x += FACE - STEP + 8.0;
        let count = text::line(ui, &count, text::UI, theme.c.text, row.right() - x);
        paint_mid(ui.painter(), &count, x, row.top() + 2.0 + FACE / 2.0);
    }
    let button = joins.then(|| {
        ui.add(
            Button::new(voice::room_join())
                .primary()
                .icon(Icon::Phone)
                .width(width),
        )
    });
    ui.add_space(4.0);
    button
}

/// One level of the menu as it is drawn.
struct Level<'a> {
    level: usize,
    entries: &'a [Entry],
    width: f32,
    fold: Option<Fold>,
    /// The open submenu's entry.
    sub: Option<usize>,
    /// The first entry takes the focus.
    focus: bool,
}

impl Level<'_> {
    /// Draws the entries; `triggers` takes the rects of those with a
    /// submenu.
    fn show(&self, ui: &mut Ui, triggers: &mut Vec<(usize, Rect)>) -> Option<Pick> {
        let mut pick = None;
        let mut index = 0;
        let mut focus = self.focus;
        for entry in self.entries {
            let id = item_id(self.level, index);
            if focus && !matches!(entry, Entry::Separator) {
                ui.memory_mut(|m| m.request_focus(id));
                focus = false;
            }
            pick = self.entry(ui, id, index, entry, triggers).or(pick);
            index += 1;
            let Entry::Fold { key, entries, .. } = entry else {
                continue;
            };
            let open = self.fold == Some(*key);
            let share = motion::presence_in(
                ui.ctx(),
                ("menu-fold", id),
                open,
                times::SMALL,
                times::SMALL_EXIT,
            );
            if share > 0.0 {
                let gap = ui.spacing().item_spacing.y;
                let full = entries.len() as f32 * (ROW + gap) - gap;
                let size = vec2(self.width, full * share);
                let (space, _) = ui.allocate_exact_size(size, Sense::hover());
                let inner = Rect::from_min_size(space.min, vec2(self.width, full));
                let mut inside = text::clipped(ui, space.expand2(vec2(4.0, 0.0)));
                let mut inside = inside.new_child(egui::UiBuilder::new().max_rect(inner));
                for (i, entry) in entries.iter().enumerate() {
                    let id = item_id(self.level, index + i);
                    let picked = self.entry(&mut inside, id, index + i, entry, triggers);
                    pick = picked.filter(|_| open).or(pick);
                }
            }
            index += entries.len();
        }
        pick
    }

    fn entry(
        &self,
        ui: &mut Ui,
        id: Id,
        index: usize,
        entry: &Entry,
        triggers: &mut Vec<(usize, Rect)>,
    ) -> Option<Pick> {
        let look = match entry {
            Entry::Separator => {
                separator(ui, self.width);
                return None;
            }
            Entry::Item(item) => item.look(),
            Entry::Choice { item, checked } => RowLook {
                checked: Some(*checked),
                ..item.look()
            },
            Entry::Radio {
                label,
                checked,
                swatch,
                ..
            } => RowLook {
                label,
                checked: Some(*checked),
                swatch: *swatch,
                ..RowLook::default()
            },
            Entry::Switch { label, on, .. } => RowLook {
                label,
                on: Some(*on),
                ..RowLook::default()
            },
            Entry::Fold {
                key, item, checked, ..
            } => RowLook {
                checked: *checked,
                unfolded: Some(self.fold == Some(*key)),
                ..item.look()
            },
            Entry::Sub { item, .. } => RowLook {
                expanded: Some(self.sub == Some(index)),
                ..item.look()
            },
        };
        let response = row(ui, id, look, self.width);
        // A pointer at rest opens and closes nothing: the keys, or an Esc
        // over the entry, have the word.
        let pointed = response.hovered() && ui.input(|input| input.pointer.delta() != Vec2::ZERO);
        match entry {
            Entry::Sub { .. } => {
                triggers.push((index, response.rect));
                let open = self.sub == Some(index);
                let keyboard = !ui.input(|input| input.pointer.any_click());
                // A click leaves open what pointing opened just before it.
                if response.clicked() && (keyboard || !open) {
                    Some(Pick::OpenSub(index, keyboard))
                } else {
                    (pointed && !open).then_some(Pick::OpenSub(index, false))
                }
            }
            Entry::Fold { key, .. } if response.clicked() => {
                Some(Pick::Fold((self.fold != Some(*key)).then_some(*key)))
            }
            Entry::Item(Item {
                disabled: false,
                act,
                ..
            })
            | Entry::Choice {
                item: Item { act, .. },
                ..
            }
            | Entry::Radio { act, .. }
            | Entry::Switch { act, .. }
                if response.clicked() =>
            {
                Some(Pick::Act(*act))
            }
            _ => (pointed && self.sub.is_some()).then_some(Pick::CloseSub),
        }
    }
}

/// `hr`: a hairline, 4 above and below.
fn separator(ui: &mut Ui, width: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 9.0), Sense::hover());
    let theme = Theme::of(ui.ctx());
    let across = r.left() + 6.0..=r.right() - 6.0;
    hairline_h(ui.painter(), &theme, across, r.top() + 4.0);
}

/// Draws the open menu, if any, and does what is picked. Call before the
/// pages: it takes Esc and the arrows first.
pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    let ctx = ui.ctx().clone();
    let Some(mut open) = state::with(&ctx, |s| s.row_menu.clone()) else {
        return;
    };
    let entries = entries(&ctx, app, &open.owner);
    if entries.is_empty() {
        state::with(&ctx, |s| s.row_menu = None);
        return;
    }
    let head = head(app, &open.owner);
    // A timed mute listed: its line and its end are shown by the minute.
    if let Some(wait) = timed_mute_wait(app, &open.owner) {
        ctx.request_repaint_after(wait);
    }

    // Esc: what is being written first, then the submenu, then the menu;
    // focus goes back. The menu stays drawn while only its submenu closes
    // (a frame without it would open it anew, with focus on its first
    // entry).
    let writes = matches!(open.owner, Owner::Account) && user_panel::takes_escape(&ctx);
    if !writes && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        let Some(sub) = open.sub.take() else {
            close(&ctx, &open, true);
            return;
        };
        ctx.memory_mut(|m| m.request_focus(item_id(0, sub.index)));
        change(&ctx, |m| m.sub = None);
    }
    let focused = ctx.memory(|m| m.focused());
    let on = |level: usize, count: usize| {
        let numbers = (0..count).chain([BACK]);
        focused.is_some_and(|f| numbers.into_iter().any(|i| item_id(level, i) == f))
    };
    let own = open.sub.and_then(|sub| match entries.get(sub.index) {
        Some(Entry::Sub { item, entries }) => Some((item.label.as_str(), entries.as_slice())),
        _ => None,
    });
    let count = |entries: &[Entry]| numbered(entries, None).len();
    let in_sub = own.is_some_and(|(_, entries)| on(1, count(entries)));
    // A submenu opened by a key takes the focus until its first entry has
    // it (a pass may be discarded while the submenu measures itself).
    if in_sub && let Some(sub) = &mut open.sub {
        sub.focus = false;
        change(&ctx, |m| {
            if let Some(sub) = &mut m.sub {
                sub.focus = false;
            }
        });
    }
    let inside = open.sub.is_some_and(|sub| sub.inside);
    if !inside {
        let own = focusable(&entries, None);
        let ids = open.head.iter().copied();
        let ids: Vec<Id> = ids.chain(own.iter().map(|i| item_id(0, *i))).collect();
        walk_ids(ui, &ids);
    }
    let mut pick: Option<Pick> = None;
    if let (Some((_, own)), Some(sub)) = (own, open.sub) {
        let mut numbers = focusable(own, open.fold);
        if sub.inside {
            numbers.insert(0, BACK);
        }
        walk(ui, 1, &numbers);
        let left = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        for (index, entry, _) in numbered(own, open.fold) {
            if let Entry::Fold { key, .. } = entry
                && focused == Some(item_id(1, index))
            {
                let unfolded = open.fold == Some(*key);
                if !unfolded && left(Key::ArrowRight) {
                    pick = Some(Pick::Fold(Some(*key)));
                } else if unfolded && left(Key::ArrowLeft) {
                    pick = Some(Pick::Fold(None));
                }
            }
        }
        if in_sub && pick.is_none() && left(Key::ArrowLeft) {
            pick = Some(Pick::CloseSub);
        }
    }
    // → on a submenu's entry opens it.
    for (i, entry) in entries.iter().enumerate() {
        if matches!(entry, Entry::Sub { .. })
            && focused == Some(item_id(0, i))
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowRight))
        {
            pick = Some(Pick::OpenSub(i, true));
        }
    }

    let key = open.owner.key();
    let screen = ctx.content_rect();
    // A menu is as wide as its longest entry, a submenu in its place too.
    let most = screen.width() - 2.0 * 8.0 - POPOVER_INSET;
    let sub_width = own.map_or(0.0, |(_, own)| menu_width(ui, own).min(most));
    let mut width = menu_width(ui, &entries);
    match head {
        Some(Head::Account) => width = width.max(user_panel::MENU_WIDTH),
        Some(Head::Room { .. }) => width = width.max(200.0),
        None => {}
    }
    if open.above.is_some() {
        width = width.max(ABOVE);
    }
    if inside {
        width = width.max(sub_width);
    }
    let width = width.min(most);
    let menu_label = open.owner.label();
    let mut triggers = Vec::new();
    let mut menu_rect = None;
    let mut left = false;
    let mut menu = Popover::new(("row-menu", key), open.anchor)
        .also_inside(open.sub.and(open.sub_rect))
        .still(open.still);
    if let Some(pointer) = open.pointer {
        menu = menu.at(pointer);
    }
    if matches!(open.owner, Owner::Account) {
        menu = menu.above();
    }
    let mut heads = Vec::new();
    let shown = menu.show(&ctx, |ui| {
        let panel = popover::panel(ui.ctx());
        menu_rect = Some(panel);
        // `role="menu"` named by its row.
        let named = ui.interact(panel, Id::unique("row-menu-name"), Sense::hover());
        crate::widgets::announce(&named, egui::Role::Menu, &menu_label);
        ui.spacing_mut().item_spacing.y = 2.0;
        let step = Some(usize::from(inside));
        motion::steps(ui, ("row-menu-steps", key), step, |ui| {
            if let (true, Some(sub), Some((label, own))) = (inside, open.sub, own) {
                let back = RowLook {
                    label,
                    icon: Some(Icon::Back),
                    ..RowLook::default()
                };
                let id = item_id(1, BACK);
                let back = row(ui, id, back, width);
                let hint = shell::row_menu_back();
                ui.ctx()
                    .accesskit_node_builder(id, |node| node.set_description(hint));
                separator(ui, width);
                let level = Level {
                    level: 1,
                    entries: own,
                    width,
                    fold: open.fold,
                    sub: None,
                    focus: sub.focus,
                };
                let picked = level.show(ui, &mut Vec::new());
                return if back.clicked() {
                    Some(Pick::CloseSub)
                } else {
                    picked
                };
            }
            if let Some(Above(draw)) = &open.above {
                left |= draw(ui, width);
                separator(ui, width);
            }
            let mut picked = None;
            match &head {
                Some(Head::Room { people, joins }) => {
                    if let Some(button) = room_head(ui, app, people, *joins, width) {
                        heads.push(button.id);
                        if button.clicked() {
                            picked = Some(Pick::Act(Act::Join));
                        }
                    }
                }
                Some(Head::Account) => heads = user_panel::you(ui, app, width),
                None => {}
            }
            let level = Level {
                level: 0,
                entries: &entries,
                width,
                fold: None,
                sub: open.sub.map(|sub| sub.index),
                focus: false,
            };
            level.show(ui, &mut triggers).or(picked)
        })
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
    if let (Some(sub), Some((label, own)), Some(menu)) = (open.sub, own, menu_rect)
        && !sub.inside
        && let Some((_, anchor)) = triggers.iter().find(|(index, _)| *index == sub.index)
    {
        let level = Level {
            level: 1,
            entries: own,
            width: sub_width,
            fold: open.fold,
            sub: None,
            focus: sub.focus,
        };
        let shown = Popover::new(("row-submenu", key, sub.index), *anchor)
            .beside(menu)
            .takes_focus(false)
            .still(sub.focus || open.still)
            .show(&ctx, |ui| {
                let panel = popover::panel(ui.ctx());
                sub_rect = Some(panel);
                let named = ui.interact(panel, Id::unique("row-submenu-name"), Sense::hover());
                crate::widgets::announce(&named, egui::Role::Menu, label);
                ui.spacing_mut().item_spacing.y = 2.0;
                level.show(ui, &mut Vec::new())
            });
        if let Some(Some(picked)) = shown {
            pick = Some(picked);
        }
    }
    if open.sub.is_some_and(|sub| sub.focus) {
        set_keyboard_focus(&ctx, true);
    }

    // Another frame only when something moved or was picked: the rects
    // feed the next frame's hit tests, a pick changes the menu.
    if open.menu_rect != menu_rect || open.sub_rect != sub_rect || pick.is_some() {
        ctx.request_repaint();
    }
    change(&ctx, |m| {
        if !inside {
            m.menu_rect = menu_rect;
        }
        m.sub_rect = sub_rect;
        m.head = heads;
    });
    match pick {
        None => {}
        Some(Pick::OpenSub(index, focus)) => {
            let Some(Entry::Sub { entries, .. }) = entries.get(index) else {
                return;
            };
            let wide = menu_width(ui, entries) + POPOVER_INSET;
            let fits = menu_rect.is_none_or(|menu| popover::fits_beside(menu, wide, screen));
            // Without a pointer's click nothing takes the menu's place.
            let clicked = focus || ctx.input(|i| i.pointer.any_click());
            if fits || clicked {
                change(&ctx, |m| {
                    m.fold = None;
                    m.sub = Some(OpenSub {
                        index,
                        focus,
                        inside: !fits,
                    });
                });
            }
        }
        Some(Pick::CloseSub) => {
            if let Some(sub) = open.sub
                && (in_sub || sub.inside)
            {
                ctx.memory_mut(|m| m.request_focus(item_id(0, sub.index)));
            }
            change(&ctx, |m| {
                m.sub = None;
                m.fold = None;
            });
        }
        Some(Pick::Fold(fold)) => change(&ctx, |m| m.fold = fold),
        Some(Pick::Act(act)) if act.stays() => run(&ctx, app, &open.owner, act),
        Some(Pick::Act(act)) => {
            let refocus =
                in_sub || on(0, count(&entries)) || open.head.iter().any(|id| focused == Some(*id));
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
}

/// Changes the open menu, if there still is one.
fn change(ctx: &egui::Context, f: impl FnOnce(&mut Open)) {
    state::with(ctx, |s| s.row_menu.as_mut().map(f));
}

/// Closes the menu; `refocus` gives the focus back to its opener.
fn close(ctx: &egui::Context, open: &Open, refocus: bool) {
    state::with(ctx, |s| s.row_menu = None);
    if refocus && let Some(opener) = open.opener {
        ctx.memory_mut(|m| m.request_focus(opener));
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
        (Owner::Server(server, name), act) => run_server(ctx, app, *server, name, act),
        (Owner::Account, Act::Presence(mode, length)) => app.client.set_presence_mode(mode, length),
        (Owner::Account, Act::Account(act)) => user_panel::run(ctx, app, act),
        (Owner::Dm(id, _) | Owner::RailDm(id, _), Act::CallDm) => {
            if crate::screens::voice::session::call(ctx, app, *id) {
                app.nav.navigate(&format!("/d/{id}"));
            }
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

/// What a server's menu alone does.
fn run_server(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, name: &str, act: Act) {
    let account = app.client.with_state(|s| s.me().map(|me| me.id));
    let account = account.unwrap_or_default();
    match act {
        Act::JoinRequests => app
            .nav
            .navigate(&crate::platform::notify::rules::join_requests_path(server)),
        Act::Flags | Act::ServerSettings => app.nav.navigate(&format!("/s/{server}/settings")),
        Act::ServerMembers => {
            let page = crate::screens::server_settings::Page::Members;
            app.nav.navigate(&page.href(server));
        }
        Act::ResumeJoins => app.client.resume_joins(server),
        Act::NewChannel => super::dialogs::open_channel(ctx, server, None, None),
        Act::NewCategory => super::dialogs::open_category(ctx, server, None),
        Act::NewEvent => super::events::open_new(ctx, app, server),
        Act::HideMuted(on) => {
            personal_list::change(ctx, account, server, |options| options.hide_muted = on);
        }
        Act::AvatarsOnly(on) => {
            personal_list::change(ctx, account, server, |options| options.avatars_only = on);
        }
        Act::ServerProfile => super::server_profile::open(ctx, server),
        Act::ChooseRoles => super::role_choice::open(ctx, server),
        Act::Rules => super::rules::open(ctx, server),
        Act::ReportServer => overlays::open_report(
            ctx,
            overlays::report::Target::Server {
                id: server,
                name: name.to_owned(),
            },
        ),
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
    /// It opens the system browser.
    pub outside: bool,
    /// A radio entry: whether it is the one set.
    pub checked: Option<bool>,
    /// A switch at the end of the line.
    pub on: Option<bool>,
    /// A radio entry's colour, as a dot before its label.
    pub swatch: Option<RoleColor>,
    /// A presence as a dot before its label.
    pub presence: Option<Presence>,
    /// A submenu's entry: whether it is open.
    pub expanded: Option<bool>,
    /// An entry that unfolds in place: whether it is open.
    pub unfolded: Option<bool>,
}

impl Item {
    fn look(&self) -> RowLook<'_> {
        RowLook {
            label: &self.label,
            icon: self.icon,
            hint: self.hint.as_deref(),
            aside: self.aside.as_deref(),
            danger: self.danger,
            disabled: self.disabled,
            outside: self.outside,
            presence: self.presence,
            ..RowLook::default()
        }
    }
}

/// An entry's height with one line.
const ROW: f32 = 32.0;
/// Where the label starts, on the grid of the channel list: 10, the icon's
/// 16, and 10.
const LABEL: f32 = 36.0;
/// A popover's padding and border, left and right.
const POPOVER_INSET: f32 = 18.0;

/// An entry: 32 high (more with a second line), its icon at 10, the label at
/// 36, a tick before the one chosen, and at the end what is set, a switch or
/// the arrow of what it opens. A disabled one is subtle, without hover, and
/// still takes the arrow keys.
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
    let inset = look.inset();
    let aside = look
        .aside
        .map(|aside| Block::single(ui, aside, text::META, c.muted));
    let end = look.end(aside.as_ref().map(Block::width));
    let room = (width - inset - end).max(40.0);
    let label = text::line(ui, look.label, text::UI, color, room);
    let hint = look
        .hint
        .map(|h| text::line(ui, h, text::META, c.muted, room));
    let height = match &hint {
        Some(h) => (6.0 + label.height() + h.height() + 6.0).max(ROW),
        None => ROW,
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let role = if look.on.is_some() {
        egui::Role::MenuItemCheckBox
    } else if look.checked.is_some() {
        egui::Role::MenuItemRadio
    } else {
        egui::Role::MenuItem
    };
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(role, !look.disabled, look.label);
        info.selected = look.checked.or(look.on);
        info
    });
    if let Some(open) = look.expanded.or(look.unfolded) {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_expanded(open));
    }
    // The hint is the entry's description (`aria-describedby`), not its name.
    let outside = look.outside.then(gelabber_i18n::app::opens_in_browser);
    let said: Vec<&str> = [look.hint.or(look.aside), outside]
        .into_iter()
        .flatten()
        .collect();
    if !said.is_empty() {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(said.join(", ")));
    }
    popover::focus_first(&response);
    let painter = ui.painter();
    let fill = if look.expanded == Some(true) {
        c.hover
    } else if look.disabled {
        egui::Color32::TRANSPARENT
    } else {
        row_fill(&response, false)
    };
    common::fill(painter, rect, theme.radius.sm, fill);
    if response.hovered() && !look.disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    let mid = rect.center().y;
    let icon_color = if look.disabled || look.danger {
        color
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
        let at = pos2(rect.left() + 10.0, mid - icons::MD / 2.0);
        icons::paint(painter, icon, at, icons::MD, icon_color);
    }
    let mut x = rect.left() + inset;
    if let Some(swatch) = look.swatch {
        let center = pos2(x - 10.0 - SWATCH / 2.0, mid);
        roles::dot(painter, center, theme.role_color(swatch), &theme);
    }
    if let Some(presence) = look.presence {
        // Without a tick's column the dot stands where the icon would.
        let center = if look.checked.is_some() {
            pos2(x - 10.0 - SWATCH / 2.0, mid)
        } else {
            pos2(rect.left() + 10.0 + icons::MD / 2.0, mid)
        };
        let under = if fill == egui::Color32::TRANSPARENT {
            c.elevated
        } else {
            c.hover
        };
        presence.paint(painter, &theme, center, SWATCH + 2.0, under);
    }
    match hint {
        Some(h) => {
            let top = rect.top() + 6.0;
            label.paint(painter, pos2(x, top));
            h.paint(painter, pos2(x, top + label.height()));
        }
        None => paint_mid(painter, &label, x, mid),
    }
    x = rect.right() - 10.0;
    if let Some(open) = look.expanded.or(look.unfolded) {
        x -= icons::MD;
        let turned = if look.unfolded.is_some() {
            2.0 * motion::toggled(ui.ctx(), ("menu-chevron", id), open)
        } else {
            3.0
        };
        let at = pos2(x + 4.0, mid - icons::MD / 2.0);
        icons::paint_spun(painter, Icon::Chevron, at, icons::MD, c.muted, turned);
    }
    if let Some(aside) = aside {
        paint_mid(painter, &aside, x - aside.width(), mid);
    }
    if let Some(mut on) = look.on {
        let size = vec2(38.0, 22.0);
        let at = Rect::from_min_size(pos2(rect.right() - 6.0 - size.x, mid - 11.0), size);
        let mut end = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt(id));
        end.add(Switch::new(&mut on).decorative());
    }
    response
}

impl RowLook<'_> {
    /// Where the label starts: after the icon's column, or at the padding
    /// where there is none (a length).
    fn inset(&self) -> f32 {
        let column = self.icon.is_some() || self.checked.is_some() || self.presence.is_some();
        let dot = self.swatch.is_some() || (self.presence.is_some() && self.checked.is_some());
        let start = if column { LABEL } else { 10.0 };
        start + if dot { SWATCH + 10.0 } else { 0.0 }
    }

    /// What stands after the label, with its distance to it.
    fn end(&self, aside: Option<f32>) -> f32 {
        let chevron = self.expanded.is_some() || self.unfolded.is_some();
        10.0 + if chevron { 10.0 + icons::MD - 4.0 } else { 0.0 }
            + aside.map_or(0.0, |aside| 16.0 + aside)
            + if self.on.is_some() { 38.0 + 10.0 } else { 0.0 }
    }
}

/// Wide enough for the longest entry, unfolded or not, and at least the
/// popover's 180.
fn menu_width(ui: &Ui, entries: &[Entry]) -> f32 {
    let w = |s: &str, style| Block::single(ui, s, style, egui::Color32::WHITE).width();
    let item = |look: RowLook<'_>| {
        let label = w(look.label, text::UI);
        let label = look.hint.map_or(label, |h| label.max(w(h, text::META)));
        look.inset() + label + look.end(look.aside.map(|a| w(a, text::META)))
    };
    let widest = numbered(entries, None)
        .into_iter()
        .map(|(_, entry, _)| match entry {
            Entry::Separator => 0.0,
            Entry::Item(own) => item(own.look()),
            Entry::Choice { item: own, checked } => item(RowLook {
                checked: Some(*checked),
                ..own.look()
            }),
            Entry::Radio { label, swatch, .. } => item(RowLook {
                label,
                checked: Some(false),
                swatch: *swatch,
                ..RowLook::default()
            }),
            Entry::Switch { label, on, .. } => item(RowLook {
                label,
                on: Some(*on),
                ..RowLook::default()
            }),
            Entry::Fold {
                item: own, checked, ..
            } => item(RowLook {
                checked: *checked,
                unfolded: Some(false),
                ..own.look()
            }),
            Entry::Sub { item: own, .. } => item(RowLook {
                expanded: Some(false),
                ..own.look()
            }),
        })
        .fold(0.0, f32::max);
    widest.ceil().max(180.0 - POPOVER_INSET)
}

/// The least width of a menu with something over its entries.
const ABOVE: f32 = 280.0;

/// `.role-dot`.
const SWATCH: f32 = 10.0;

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use gelabber_client::SettingScope;

    /// The entries as text: "▸" before what a submenu holds, "▾" before what
    /// unfolds.
    pub(in crate::screens::shell) fn outline(entries: &[Entry]) -> Vec<String> {
        let inside = |entries: &[Entry]| outline(entries).join(" | ");
        let mark = |on: bool| if on { "(•)" } else { "( )" };
        entries
            .iter()
            .map(|entry| match entry {
                Entry::Item(item) => item.label.clone(),
                Entry::Radio { label, checked, .. } => format!("{} {label}", mark(*checked)),
                Entry::Choice { item, checked } => format!("{} {}", mark(*checked), item.label),
                Entry::Switch { label, on, .. } => format!("{} {label}", mark(*on)),
                Entry::Fold { item, entries, .. } => {
                    format!("{} ▾ {}", item.label, inside(entries))
                }
                Entry::Sub { item, entries } => format!("{} ▸ {}", item.label, inside(entries)),
                Entry::Separator => "—".into(),
            })
            .collect()
    }

    /// The item an entry shows.
    fn item_of(entry: &Entry) -> &Item {
        match entry {
            Entry::Item(item)
            | Entry::Choice { item, .. }
            | Entry::Fold { item, .. }
            | Entry::Sub { item, .. } => item,
            other => panic!("no item: {other:?}"),
        }
    }

    /// What "Benachrichtigungen" of `entries` holds.
    fn notifications(entries: &[Entry]) -> &[Entry] {
        let Some(Entry::Sub { entries, .. }) = entries.get(1) else {
            panic!("no submenu: {entries:?}");
        };
        entries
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

    /// A voice channel's notifications are the same submenu as a text
    /// channel's: the levels, muting, and the dialog with the rest.
    #[test]
    fn a_voice_channels_notifications_are_the_same_submenu() {
        let now = chrono::Utc::now();
        let (id, server) = (Uuid::from_u128(2), Uuid::from_u128(1));
        let text = Target::channel(id, server, "Sofa".into());
        let voice = Target {
            voice_chat: true,
            ..Target::channel(id, server, "Sofa".into())
        };
        let menu = |target| {
            let follows = Some(notify::Follows::Server(NotificationLevel::All));
            let own = notify::Setting::default();
            outline(&notification_entries(target, own, follows, None, true, now))
        };
        assert_eq!(menu(&voice), menu(&text));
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

    const STILL: Moves = Moves {
        up: false,
        down: false,
    };

    /// GEL-909: one menu for a server, from the rail and from its name.
    /// What waits comes first, then what is done every day; the rest is
    /// under "Mehr", and leaving is last.
    #[test]
    fn a_servers_menu_starts_with_what_waits_and_ends_with_leaving() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let menu = |facts: &ServerFacts| outline(&server_entries(facts, vec![], STILL, None));
        let member = ServerFacts {
            invites: true,
            ..Default::default()
        };
        assert_eq!(
            menu(&member),
            [
                "Leute einladen",
                "—",
                "Ansicht ▸ ( ) Stumme Kanäle ausblenden | ( ) Leute nur als Gesichter",
                "Serverprofil bearbeiten",
                "—",
                "Mitglieder",
                "Mehr ▸ Nach oben | Nach unten | — | Server melden",
                "—",
                "Server verlassen",
            ]
        );
        let entries = server_entries(&member, vec![], STILL, None);
        let leave = item_of(entries.last().expect("an entry"));
        assert!(leave.danger && leave.act == Act::Leave);

        let owner = ServerFacts {
            owner: true,
            invites: true,
            creates: true,
            events: true,
            settings: true,
            requests: 2,
            paused: true,
            ..Default::default()
        };
        let own = menu(&owner);
        assert_eq!(
            own[..5],
            [
                "2 Personen möchten beitreten",
                "Beitritte fortsetzen",
                "—",
                "Leute einladen",
                "Neu ▸ Kanal | Kategorie | Event",
            ]
        );
        assert!(own.iter().any(|entry| entry == "Servereinstellungen"));
        assert!(!own.iter().any(|entry| entry.contains("verlassen")));
        // GEL-327: only those who may invite are offered to.
        assert!(!menu(&ServerFacts::default()).contains(&"Leute einladen".to_owned()));
    }

    /// GEL-189 and GEL-192: along the rail, greyed out at its ends, into its
    /// folders and out of them.
    #[test]
    fn a_server_moves_along_the_rail_and_into_folders() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let more = |others: &[&str], inside| {
            let others = others.iter().map(|name| (Uuid::nil(), (*name).to_owned()));
            let choices = FolderChoices {
                others: others.collect(),
                inside,
            };
            let top = Moves {
                up: false,
                down: true,
            };
            let entries = server_entries(&ServerFacts::default(), vec![], top, Some(choices));
            let more = entries.into_iter().find_map(|entry| match entry {
                Entry::Sub { item, entries } if item.label == "Mehr" => Some(entries),
                _ => None,
            });
            more.expect("the rest")
        };
        let alone = more(&[], false);
        assert_eq!(
            outline(&alone)[..3],
            [
                "Nach oben",
                "Nach unten",
                "Zu Ordner hinzufügen… ▾ Neuer Ordner"
            ]
        );
        assert!(item_of(&alone[0]).disabled && !item_of(&alone[1]).disabled);
        assert_eq!(
            outline(&more(&["Spiele"], true))[2..4],
            [
                "Zu Ordner hinzufügen… ▾ Spiele | Neuer Ordner",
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
        let [rename, color, _, up, down, _, ungroup] = menu.as_slice() else {
            panic!("{menu:?}");
        };
        assert_eq!(
            [up, down, rename, ungroup],
            ["Nach oben", "Nach unten", "Umbenennen", "Ordner auflösen"]
        );
        assert!(color.starts_with("Farbe ▸ ( ) "), "{color}");
        assert_eq!(color.matches("(•)").count(), 1, "{color}");
        assert!(
            outline(&folder_entries(moves, None))[1].ends_with("(•) Keine Farbe"),
            "the last one without a colour"
        );
    }

    /// What "Benachrichtigungen" holds: the levels with what holds now, how
    /// long to mute, and the dialog with the rest.
    #[test]
    fn notifications_offer_levels_muting_and_the_rest() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        const MUTE: &str = "Stumm für ▾ 15 Minuten | 1 Stunde | 3 Stunden | 8 Stunden | 24 Stunden | 3 Tage | Bis ich es wieder einschalte";
        let now = chrono::Utc::now();
        let server = Uuid::from_u128(1);
        let menu = |target: &Target, own, follows| {
            let entries = notification_entries(target, own, follows, None, true, now);
            assert_eq!(item_of(&entries[0]).label, "Als gelesen markieren");
            outline(notifications(&entries))
        };
        let level = |level| notify::Setting {
            level: Some(level),
            ..Default::default()
        };
        let channel = Target::channel(Uuid::from_u128(2), server, "#spiele".into());
        let inherited = Some(notify::Follows::Server(NotificationLevel::Mentions));
        assert_eq!(
            menu(&channel, notify::Setting::default(), inherited),
            [
                "(•) Wie der Server (Nur @Erwähnungen)",
                "( ) Alle Nachrichten",
                "( ) Nur @Erwähnungen",
                "( ) Nichts",
                "—",
                MUTE,
                "Mehr",
            ]
        );
        assert_eq!(
            menu(&channel, level(NotificationLevel::None), inherited)[3],
            "(•) Nichts"
        );
        // GEL-203: a server follows its default; "all" of its own is a
        // choice apart from it.
        let home = Target::server(server, "Wohnzimmer");
        let default = Some(notify::Follows::Default(NotificationLevel::Mentions));
        assert_eq!(
            menu(&home, level(NotificationLevel::All), default)[..2],
            [
                "( ) Server-Standard: Nur @Erwähnungen",
                "(•) Alle Nachrichten"
            ]
        );
        // Every message of a conversation is for you: there is no level.
        let dm = Target::dm(Uuid::from_u128(3), "Jonas".into());
        assert_eq!(menu(&dm, notify::Setting::default(), None), [MUTE, "Mehr"]);
        let all = Target::all_dms();
        assert_eq!(
            outline(&notification_entries(
                &all,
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
            outline(&place_entries(&open)),
            ["Anheften", "Unterhaltung schließen"]
        );
        let pinned = dm(serde_json::json!({"pinned_at": "2026-12-21T08:00:00Z"}));
        assert_eq!(
            outline(&place_entries(&pinned)),
            ["Lösen", "Unterhaltung schließen"]
        );
        let request = dm(serde_json::json!({"request": {"incoming": false, "remaining": 2}}));
        assert_eq!(outline(&place_entries(&request)), ["Anheften"]);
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

    /// Marking read waits for something unread.
    #[test]
    fn mark_read_waits_for_something_unread() {
        let now = chrono::Utc::now();
        let dm = Target::dm(Uuid::from_u128(3), "Jonas".into());
        for unread in [false, true] {
            let own = notify::Setting::default();
            let entries = notification_entries(&dm, own, None, None, unread, now);
            let read = item_of(&entries[0]);
            assert_eq!((read.act, read.disabled), (Act::MarkRead, !unread));
        }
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
        // The menu says so before the submenu opens.
        let own = item_of(&entries[1]);
        assert_eq!(own.hint.as_deref(), Some("Stumm über Wohnzimmer"));
        assert_eq!(own.icon, Some(Icon::BellOff));
        let mute = item_of(&notifications(&entries)[5]);
        assert_eq!(mute.label, "Server-Stummschaltung aufheben");
        assert_eq!(mute.act, Act::UnmuteAbove);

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
        let entries = notification_entries(&spiele, own, follows, Some(&muted), true, now);
        assert_eq!(
            outline(notifications(&entries))[5],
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
        let hint = &item_of(&entries[1]).hint;
        assert_eq!(hint.as_deref(), Some("Stumm über Plaudern"));
        let inside = outline(notifications(&entries));
        assert_eq!(inside[0], "(•) Wie die Kategorie (Nur @Erwähnungen)");
        assert_eq!(inside[5], "Stummschaltung der Kategorie aufheben");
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
        let hint = &item_of(&entries[1]).hint;
        assert_eq!(hint.as_deref(), Some("Stumm, bis du es aufhebst"));
        let end = item_of(&notifications(&entries)[0]);
        assert_eq!(end.label, "Stummschaltung aufheben");
        assert_eq!(end.act, Act::Unmute);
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
        for _ in 0..20 {
            if focused_label(&harness).as_deref() == Some("allgemein") {
                break;
            }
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
        assert!(harness.query_by_label("Alle Nachrichten").is_none());
        press(&mut harness, Row::Escape, 0);
        assert_eq!(
            seen,
            [
                "Als gelesen markieren",
                "Benachrichtigungen",
                "Wie der Server (Alle Nachrichten)",
                "Alle Nachrichten",
                "Benachrichtigungen",
                "Kanal verwalten",
                "Als gelesen markieren",
                "Benachrichtigungen",
                "Wie der Server (Alle Nachrichten)",
                "Benachrichtigungen",
                "allgemein",
            ]
        );
        assert!(harness.query_by_label("Kanal verwalten").is_none());
        shortcut_sheet::press(&mut harness, Row::EntryMenuKey, 0);
        wait_for_label(&mut harness, "Kanal verwalten");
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
        for _ in 0..20 {
            if focused_label(&harness).as_deref() == Some("allgemein") {
                break;
            }
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
        }
        assert_eq!(focused_label(&harness).as_deref(), Some("allgemein"));
        harness.key_press_modifiers(Modifiers::SHIFT, Key::F10);
        wait_for_label(&mut harness, "Kanal verwalten");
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
