//! The workspace grid shared by the shell and the pages (web shell.css,
//! index.css at a 1280×800 desktop): rail, sidebar column, page, members.
//!
//! The channel list folds away and both sidebars take the width the user
//! dragged them to (GEL-34, components/sidebarLayout.ts): kept in the
//! context, stored across restarts by the platform (`native-state.json`).
//! A narrow window (as drawn: points at the text size) has no room for
//! them beside the page (GEL-259): there their buttons open them for now,
//! one at a time, and the stored choice comes back once the window is wider.
//!
//! Right of the page is one place with one thing in it at a time
//! ([`Right`]). It never lies over the text: the page gives way to it, then
//! the channel list, and up to [`NAVIGATION_BREAKPOINT`] it is a view of its
//! own with a way back.

use egui::{Context, Id, Rect, pos2};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const RAIL_WIDTH: f32 = 64.0;
pub const SIDEBAR_WIDTH: f32 = 224.0;
pub const MEMBERS_WIDTH: f32 = 248.0;
pub const HEADER_HEIGHT: f32 = 52.0;
/// The narrowest and widest a sidebar gets (`WIDTH_MIN`, `WIDTH_MAX`).
pub const WIDTH_MIN: f32 = 200.0;
pub const WIDTH_MAX: f32 = 360.0;
/// Up to this width the channel list is folded (sidebarLayout.ts
/// `NAVIGATION_BREAKPOINT`); the rail stays.
pub const NAVIGATION_BREAKPOINT: f32 = 800.0;
/// Up to this width the member list stands beside the page only once its
/// button asked for it.
pub const MEMBERS_BREAKPOINT: f32 = 1130.0;
/// What is looked up in a conversation, beside it.
pub const LOOKUP_WIDTH: f32 = 320.0;
const LOOKUP_MIN: f32 = 280.0;
/// A drag this far below the minimum folds the sidebar away.
pub const COLLAPSE_BELOW: f32 = WIDTH_MIN - 60.0;
/// The page between the sidebars keeps at least this much.
pub const PAGE_MIN: f32 = 440.0;
/// One arrow key press on a sidebar's edge.
pub const KEY_STEP: f32 = 16.0;
/// Where a header line starts its title: after the channel list's button
/// (`.workspace-main .lr-channel-header`, 52 instead of 20).
pub const HEADER_LEAD: f32 = 32.0;
/// The room the folded channel list's user panel takes at the rail's foot
/// (`.is-nav-collapsed .server-rail` padding).
pub const RAIL_PANEL_HEIGHT: f32 = 112.0;

/// The chat beside a voice channel's stage (GEL-211,
/// components/voiceChatState.ts): its narrowest, default and widest width.
pub const CHAT_MIN: f32 = 320.0;
pub const CHAT_DEFAULT: f32 = 340.0;
pub const CHAT_MAX: f32 = 560.0;
/// The stage beside the chat keeps two cameras in a row. A window 1280 wide
/// with both sidebars at their defaults leaves 744: the chat then folds the
/// member list away.
pub const STAGE_MIN: f32 = 468.0;
/// A busy stage keeps three cameras in a row: more than
/// [`STAGE_BUSY_PEOPLE`] in the room, or a Live on stage (design review
/// F24, GEL-512; voiceChatState.ts `stageMin`).
pub const STAGE_MIN_BUSY: f32 = 640.0;
pub const STAGE_BUSY_PEOPLE: usize = 6;

/// The stage's minimum beside the chat for a room of `people` (`live`:
/// someone in it is live).
pub fn stage_min(people: usize, live: bool) -> f32 {
    if live || people > STAGE_BUSY_PEOPLE {
        STAGE_MIN_BUSY
    } else {
        STAGE_MIN
    }
}
/// A drag this far below the minimum closes the chat.
const CHAT_CLOSE_BELOW: f32 = CHAT_MIN - 60.0;

/// What the user chose for the sidebars; `None` is the default width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sidebars {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<f32>,
    /// The channel list is folded away; the rail stays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// The width of the chat beside a voice channel's stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<f32>,
    /// That chat is open, on every voice channel.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat_open: bool,
    /// The peer's profile is a column beside every DM (GEL-324).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dm_profile: bool,
}

impl Sidebars {
    /// A damaged or hand-edited file's widths are brought into range.
    pub fn sane(self) -> Self {
        let width = |w: Option<f32>| w.filter(|w| w.is_finite()).map(clamp_width);
        Self {
            sidebar: width(self.sidebar),
            members: width(self.members),
            collapsed: self.collapsed,
            chat: self
                .chat
                .filter(|w| w.is_finite())
                .map(|w| clamp_chat(w, CHAT_MAX)),
            chat_open: self.chat_open,
            dm_profile: self.dm_profile,
        }
    }
}

pub fn clamp_chat(width: f32, max: f32) -> f32 {
    width.min(max).max(CHAT_MIN).round()
}

/// How a voice channel's page holds its chat (`VoiceChatLayout`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChatLayout {
    /// Beside the stage, `chat` wide; the edge moves it up to `max`.
    Column { chat: f32, max: f32 },
    /// In place of the stage, as wide as the page.
    Panel,
}

/// What a page `page` wide has room for (`voiceChatLayout`): stage and chat
/// side by side while the stage keeps its minimum (`stage`, see
/// [`stage_min`]) and the chat CHAT_MIN, else the chat alone. The chosen
/// width gives way to the stage.
pub fn chat_layout(page: f32, chosen: Option<f32>, stage: f32) -> ChatLayout {
    if page < stage + CHAT_MIN {
        return ChatLayout::Panel;
    }
    let max = CHAT_MAX.min((page - stage).round());
    ChatLayout::Column {
        chat: clamp_chat(chosen.unwrap_or(CHAT_DEFAULT), max),
        max,
    }
}

/// What a key does on the chat's edge (`chatEdgeKey`): `Some(Some(width))`,
/// `Some(None)` to close the chat, or `None` for a key it leaves alone. The
/// edge is the chat's left one, so Left widens it.
pub fn chat_edge_key(key: egui::Key, width: f32, max: f32) -> Option<Option<f32>> {
    use egui::Key;
    match key {
        Key::ArrowLeft => Some(Some(clamp_chat(width + KEY_STEP, max))),
        Key::ArrowRight => Some(Some(clamp_chat(width - KEY_STEP, max))),
        Key::Home => Some(Some(CHAT_MIN)),
        Key::End => Some(Some(max)),
        Key::Enter => Some(None),
        _ => None,
    }
}

/// Whether the chat's edge has room to move (`chatEdgeMoves`): a range
/// under one key step would show the resize cursor for a few pixels and
/// close the chat on a drag to the right (design review F23).
pub fn chat_edge_moves(max: f32) -> bool {
    max - CHAT_MIN >= KEY_STEP
}

/// The width a drag asks for (`chatDragWidth`), or `None` once it goes well
/// under the minimum. `delta` is how far the pointer moved to the right.
pub fn chat_drag_width(start: f32, delta: f32, max: f32) -> Option<f32> {
    let raw = start - delta;
    (raw >= CHAT_CLOSE_BELOW).then(|| clamp_chat(raw, max))
}

/// A width for the chat; `None` goes back to the default.
pub fn set_chat_width(ctx: &Context, width: Option<f32>) {
    let mut s = sidebars(ctx);
    s.chat = width.map(|w| clamp_chat(w, CHAT_MAX));
    set_sidebars(ctx, s);
}

/// Where the page has no room for a column the chat covers the stage: the
/// voice channel it does that for. Not stored: a narrow window opens a
/// voice channel on its stage.
fn chat_panel_id() -> Id {
    Id::unique("gelabber-voice-chat-panel")
}

/// Whether the chat of `channel` shows in this layout (`chatShown`).
pub fn chat_shown(ctx: &Context, channel: Uuid, layout: ChatLayout) -> bool {
    match layout {
        ChatLayout::Column { .. } => sidebars(ctx).chat_open,
        ChatLayout::Panel => ctx.data(|d| d.get_temp::<Uuid>(chat_panel_id())) == Some(channel),
    }
}

pub fn set_chat_shown(ctx: &Context, channel: Uuid, layout: ChatLayout, shown: bool) {
    match layout {
        ChatLayout::Column { .. } => {
            let mut s = sidebars(ctx);
            s.chat_open = shown;
            set_sidebars(ctx, s);
        }
        ChatLayout::Panel => ctx.data_mut(|d| {
            if shown {
                d.insert_temp(chat_panel_id(), channel);
            } else {
                d.remove::<Uuid>(chat_panel_id());
            }
        }),
    }
}

/// Closes the chat that covers a stage: the page left that voice channel,
/// and a narrow window opens a voice channel on its stage.
pub fn close_chat_panel(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Uuid>(chat_panel_id()));
}

/// Which sidebar an edge belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Channels,
    Members,
}

pub fn clamp_width(width: f32) -> f32 {
    width.clamp(WIDTH_MIN, WIDTH_MAX).round()
}

fn sidebars_id() -> Id {
    Id::unique("gelabber-sidebars")
}

pub fn sidebars(ctx: &Context) -> Sidebars {
    ctx.data(|d| d.get_temp(sidebars_id())).unwrap_or_default()
}

pub fn set_sidebars(ctx: &Context, sidebars: Sidebars) {
    ctx.data_mut(|d| d.insert_temp(sidebars_id(), sidebars.sane()));
}

/// A width for one side; `None` goes back to its default.
pub fn set_width(ctx: &Context, side: Side, width: Option<f32>) {
    let mut s = sidebars(ctx);
    let width = width.map(clamp_width);
    match side {
        Side::Channels => s.sidebar = width,
        Side::Members => s.members = width,
    }
    set_sidebars(ctx, s);
}

/// What stands right of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Right {
    Members,
    /// The peer of a DM (GEL-324).
    Profile,
    /// Someone's whole profile, asked for on their card.
    Person {
        server: Option<Uuid>,
        user: Uuid,
    },
    /// What this conversation holds: its search, pins and files.
    Lookup(Uuid),
}

impl Right {
    /// The width it takes, and the least it can do with.
    fn widths(self, sidebars: Sidebars) -> (f32, f32) {
        match self {
            Self::Lookup(_) => (LOOKUP_WIDTH, LOOKUP_MIN),
            _ => (sidebars.members.unwrap_or(MEMBERS_WIDTH), WIDTH_MIN),
        }
    }
}

fn asked_id() -> Id {
    Id::unique("gelabber-right-asked")
}

/// What was asked for in the place right of the page, over the member list
/// or profile that stands there otherwise. Not stored.
pub fn asked(ctx: &Context) -> Option<Right> {
    ctx.data(|d| d.get_temp(asked_id()))
}

/// Shows `right` in that place, or with `None` what stood there before.
pub fn ask(ctx: &Context, right: Option<Right>) {
    ctx.data_mut(|d| match right {
        Some(right) => {
            d.insert_temp(asked_id(), right);
        }
        None => d.remove::<Right>(asked_id()),
    });
    if right.is_some() {
        close_drawer(ctx);
    }
}

/// Whether the place right of the page is a view of its own here.
pub fn right_full(ctx: &Context) -> bool {
    channels_narrow(ctx.content_rect().width())
}

fn right_id() -> Id {
    Id::unique("gelabber-right")
}

/// The shell says what stands right of its page in this frame.
pub fn set_right(ctx: &Context, right: Option<Right>) {
    ctx.data_mut(|d| d.insert_temp(right_id(), right));
}

fn place_id() -> Id {
    Id::unique("gelabber-right-place")
}

/// The shell says where that is drawn in this frame, for what draws itself.
pub fn set_place(ctx: &Context, place: Option<(Right, Rect)>) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(place_id(), (place, frame)));
}

/// Where to draw the look-up of `channel` in this frame.
pub fn lookup_place(ctx: &Context, channel: Uuid) -> Option<Rect> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(Option<(Right, Rect)>, u64)>(place_id()))
        .filter(|(_, at)| *at == frame)
        .and_then(|(place, _)| place)
        .filter(|(right, _)| *right == Right::Lookup(channel))
        .map(|(_, rect)| rect)
}

fn covered_id() -> Id {
    Id::unique("gelabber-page-covered")
}

/// The shell says whether something else has its page's place.
pub fn set_page_covered(ctx: &Context, covered: bool) {
    ctx.data_mut(|d| d.insert_temp(covered_id(), covered));
}

/// Whether the page stays as it is under a view of its own: it neither
/// draws nor reads anything.
pub fn page_covered(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(covered_id())).unwrap_or(false)
}

/// The way back from what stands right of the page.
pub fn close_right(ctx: &Context) {
    if asked(ctx).is_some() {
        ask(ctx, None);
    } else if matches!(drawer(ctx), Some(Drawer::Members | Drawer::Profile)) {
        close_drawer(ctx);
    }
}

/// The page something stood beside last, and how wide it was drawn.
#[derive(Clone, Copy, Default)]
struct Drawn {
    page: u64,
    window: f32,
    /// Counts the pages and window sizes: each starts where it stands.
    turn: u8,
    width: f32,
}

/// How wide the place right of the page is drawn on its way to `target`.
/// Beside another `page`, in a window of another size and under a drag it
/// is there at once.
pub fn right_drawn(ctx: &Context, page: impl std::hash::Hash, target: f32) -> f32 {
    let id = Id::unique("gelabber-right-drawn");
    let mut drawn: Drawn = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let (page, window) = (egui::util::hash(page), ctx.content_rect().width());
    if (drawn.page, drawn.window) != (page, window) {
        (drawn.page, drawn.window) = (page, window);
        drawn.turn = (drawn.turn + 1) % 4;
        drawn.width = target;
    }
    let seconds = if ctx.input(|i| i.pointer.any_down()) {
        0.0
    } else if target < drawn.width {
        RIGHT_OUT
    } else {
        RIGHT_IN
    };
    drawn.width = crate::widgets::motion::settle(ctx, id.with(drawn.turn), target, seconds);
    ctx.data_mut(|d| d.insert_temp(id, drawn));
    drawn.width
}

/// It comes with the chat giving way in the same beat, and goes faster.
const RIGHT_IN: f32 = 0.200;
const RIGHT_OUT: f32 = 0.140;

/// The channel list folds away for what stands right of a page that would
/// otherwise get too narrow.
fn squeezed(ctx: &Context) -> bool {
    let right = ctx.data(|d| d.get_temp::<Option<Right>>(right_id()));
    let width = ctx.content_rect().width();
    right.flatten().is_some_and(|right| {
        let (_, least) = right.widths(sidebars(ctx));
        !channels_narrow(width) && RAIL_WIDTH + WIDTH_MIN + least + PAGE_MIN > width
    })
}

/// A side column a narrow window shows for now (the web's drawers): not
/// stored, and one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawer {
    Channels,
    Members,
    /// A DM's profile (GEL-324).
    Profile,
}

fn drawer_id() -> Id {
    Id::unique("gelabber-sidebar-drawer")
}

fn drawer(ctx: &Context) -> Option<Drawer> {
    ctx.data(|d| d.get_temp(drawer_id()))
}

fn set_drawer(ctx: &Context, drawer: Option<Drawer>) {
    ctx.data_mut(|d| match drawer {
        Some(drawer) => {
            d.insert_temp(drawer_id(), drawer);
        }
        None => d.remove::<Drawer>(drawer_id()),
    });
}

/// The page went elsewhere, or the window got room for the open column:
/// what was open for now closes.
pub fn close_drawer(ctx: &Context) {
    set_drawer(ctx, None);
}

/// Closes a drawer whose column the window now has room for, so a window
/// narrowed again starts without it.
pub fn settle_drawer(ctx: &Context) {
    let width = ctx.content_rect().width();
    let roomy = match drawer(ctx) {
        Some(Drawer::Channels) => !channels_narrow(width),
        Some(Drawer::Members) => members_beside(width),
        Some(Drawer::Profile) => members_beside(width),
        None => false,
    };
    if roomy {
        close_drawer(ctx);
    }
}

/// Whether a window `width` wide folds the channel list.
pub fn channels_narrow(width: f32) -> bool {
    width <= NAVIGATION_BREAKPOINT
}

/// Whether a window `width` wide has the member list beside the page
/// without being asked.
pub fn members_beside(width: f32) -> bool {
    width > MEMBERS_BREAKPOINT
}

/// Whether the channel list is folded away now: the user's choice, or in
/// a narrow window unless its button opened it for now.
pub fn collapsed(ctx: &Context) -> bool {
    if channels_narrow(ctx.content_rect().width()) {
        return drawer(ctx) != Some(Drawer::Channels);
    }
    sidebars(ctx).collapsed || squeezed(ctx)
}

/// Folds or opens the channel list; in a narrow window for now only.
pub fn set_collapsed(ctx: &Context, collapsed: bool) {
    if channels_narrow(ctx.content_rect().width()) {
        if !collapsed {
            ask(ctx, None);
            set_drawer(ctx, Some(Drawer::Channels));
        } else if drawer(ctx) == Some(Drawer::Channels) {
            close_drawer(ctx);
        }
        return;
    }
    if !collapsed && squeezed(ctx) {
        // One of the two: the list comes back in its place.
        close_right(ctx);
    }
    let mut s = sidebars(ctx);
    s.collapsed = collapsed;
    set_sidebars(ctx, s);
}

/// The widths the columns get in a window `viewport` wide (`fitWidths`):
/// the chosen ones, unless the page would drop under PAGE_MIN. Then what
/// stands right of it gives way first, then the channel list, each down to
/// its least. [`columns`] leaves out what a narrow window folds.
pub fn fit(viewport: f32, sidebars: Sidebars, right: Option<Right>) -> (f32, f32) {
    let sidebar = sidebars.sidebar.unwrap_or(SIDEBAR_WIDTH);
    let members_shown = right.is_some();
    let (members, least) = right.unwrap_or(Right::Members).widths(sidebars);
    let sidebar_takes = !sidebars.collapsed;
    let mut over = RAIL_WIDTH
        + if sidebar_takes { sidebar } else { 0.0 }
        + if members_shown { members } else { 0.0 }
        + PAGE_MIN
        - viewport;
    let mut fitted_members = members;
    let mut fitted_sidebar = sidebar;
    if over > 0.0 && members_shown {
        let give = over.min((members - least).max(0.0));
        fitted_members -= give;
        over -= give;
    }
    if over > 0.0 && sidebar_takes {
        let give = over.min((sidebar - WIDTH_MIN).max(0.0));
        fitted_sidebar -= give;
    }
    (fitted_sidebar, fitted_members)
}

/// The shell's columns for one pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    /// The channel list's width; 0 while it is folded away.
    pub sidebar: f32,
    /// The width of what stands right of the page, where something does.
    pub members: f32,
    /// The sidebar's width as its edge reports it (folded: the one it
    /// comes back with).
    pub sidebar_open: f32,
    /// The channel list lies over the page, opened for now in a narrow
    /// window: the page keeps its folded width under it.
    pub over: bool,
    /// A view of its own has the page's place: it stays, unseen.
    pub covered: bool,
}

impl Columns {
    /// Where the page shows: after the rail and the channel list.
    pub fn page_left(&self, screen: Rect) -> f32 {
        screen.left() + RAIL_WIDTH + self.sidebar
    }
}

/// The columns in `screen` with `right` beside the page (nothing in a
/// narrow window, where it is a view of its own).
pub fn columns(ctx: &Context, screen: Rect, right: Option<Right>) -> Columns {
    let s = Sidebars {
        collapsed: collapsed(ctx),
        ..sidebars(ctx)
    };
    let right = right.filter(|_| !channels_narrow(screen.width()));
    let (sidebar, members) = fit(screen.width(), s, right);
    Columns {
        sidebar: if s.collapsed { 0.0 } else { sidebar },
        members,
        sidebar_open: sidebar,
        over: !s.collapsed && channels_narrow(screen.width()),
        covered: false,
    }
}

/// The page column between the sidebar and the `right` points of what
/// stands beside it; none wide in a window narrower than the columns. Under
/// a channel list that lies over it, it starts at the rail.
pub fn page_rect(screen: Rect, columns: Columns, right: f32) -> Rect {
    let right = screen.right() - right;
    let left = if columns.over {
        screen.left() + RAIL_WIDTH
    } else {
        columns.page_left(screen)
    };
    Rect::from_min_max(
        pos2(left, screen.top()),
        pos2(right.max(left), screen.bottom()),
    )
}

/// What a key does on a sidebar's edge (`edgeKey`, the WAI-ARIA window
/// splitter): `Some(Some(width))`, `Some(None)` to fold the side away, or
/// `None` for a key it leaves alone. Arrows move the edge, so on the
/// right-hand member list Left widens it.
pub fn edge_key(side: Side, key: egui::Key, width: f32) -> Option<Option<f32>> {
    use egui::Key;
    let (widen, narrow) = match side {
        Side::Channels => (Key::ArrowRight, Key::ArrowLeft),
        Side::Members => (Key::ArrowLeft, Key::ArrowRight),
    };
    match key {
        k if k == widen => Some(Some(clamp_width(width + KEY_STEP))),
        k if k == narrow => Some(Some(clamp_width(width - KEY_STEP))),
        Key::Home => Some(Some(WIDTH_MIN)),
        Key::End => Some(Some(WIDTH_MAX)),
        Key::Enter => Some(None),
        _ => None,
    }
}

/// The width a drag asks for (`dragWidth`), or `None` once it goes well
/// under the minimum. `delta` is how far the pointer moved to the right.
pub fn drag_width(side: Side, start: f32, delta: f32) -> Option<f32> {
    let raw = match side {
        Side::Channels => start + delta,
        Side::Members => start - delta,
    };
    (raw >= COLLAPSE_BELOW).then(|| clamp_width(raw))
}

fn members_id() -> Id {
    Id::unique("gelabber-members-visible")
}

/// The open chat of the voice channel on the page needs the member list's
/// room to stand beside its stage (GEL-211, memberPanelState.ts `chatRoom`).
fn chat_room_id() -> Id {
    Id::unique("gelabber-members-chat-room")
}

/// The user showed the list anyway, while the chat needs its room.
fn kept_id() -> Id {
    Id::unique("gelabber-members-kept-over-chat")
}

/// Whether the member panel is open (the header's members button): not
/// while something else has its place. A voice channel's open
/// chat folds it away where only its room lets the chat stand beside the
/// stage, until its button shows it again; neither is remembered. A narrow
/// window shows it only while its button opened it there.
pub fn members_visible(ctx: &Context) -> bool {
    if asked(ctx).is_some() {
        return false;
    }
    if !members_beside(ctx.content_rect().width()) {
        return drawer(ctx) == Some(Drawer::Members);
    }
    let folded = ctx.data(|d| {
        d.get_temp::<bool>(chat_room_id()).unwrap_or(false)
            && !d.get_temp::<bool>(kept_id()).unwrap_or(false)
    });
    members_chosen(ctx) && !folded
}

/// Whether the list is shown from the user's own choice, before any chat
/// folds it (`useMemberPanelChosen`).
pub fn members_chosen(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(members_id())).unwrap_or(true)
}

pub fn set_members_visible(ctx: &Context, visible: bool) {
    ctx.data_mut(|d| d.insert_temp(members_id(), visible));
}

/// The member list's button (`toggleMemberPanel`). Over the chat that
/// folded it, or back to the chat: not remembered. Shown from the user's
/// own choice, it stays shown over the chat too. In a narrow window it
/// opens or closes the list for now. Over what has the list's place, it
/// brings the list back.
pub fn toggle_members(ctx: &Context) {
    if asked(ctx).is_some() {
        ask(ctx, None);
        if members_visible(ctx) {
            return;
        }
    }
    if !members_beside(ctx.content_rect().width()) {
        let open = drawer(ctx) == Some(Drawer::Members);
        set_drawer(ctx, (!open).then_some(Drawer::Members));
        return;
    }
    let room = ctx.data(|d| d.get_temp::<bool>(chat_room_id()).unwrap_or(false));
    if room {
        let kept = ctx.data(|d| d.get_temp::<bool>(kept_id()).unwrap_or(false));
        if members_visible(ctx) {
            if kept {
                ctx.data_mut(|d| d.insert_temp(kept_id(), false));
                return;
            }
        } else {
            ctx.data_mut(|d| d.insert_temp(kept_id(), true));
            if members_chosen(ctx) {
                return;
            }
        }
    }
    set_members_visible(ctx, !members_chosen(ctx));
}

/// Whether a DM shows its peer's profile (GEL-324): beside the page from
/// the stored choice, in a window without room for the column only while
/// its toggle opened it there.
pub fn profile_visible(ctx: &Context) -> bool {
    if asked(ctx).is_some() {
        return false;
    }
    if !members_beside(ctx.content_rect().width()) {
        return drawer(ctx) == Some(Drawer::Profile);
    }
    sidebars(ctx).dm_profile
}

/// The profile's toggle: the stored choice, in a narrow window for now.
pub fn toggle_profile(ctx: &Context) {
    if asked(ctx).is_some() {
        ask(ctx, None);
        if profile_visible(ctx) {
            return;
        }
    }
    if !members_beside(ctx.content_rect().width()) {
        let open = drawer(ctx) == Some(Drawer::Profile);
        set_drawer(ctx, (!open).then_some(Drawer::Profile));
        return;
    }
    let mut s = sidebars(ctx);
    s.dm_profile = !s.dm_profile;
    set_sidebars(ctx, s);
}

/// The voice chat says whether its open column needs the list's room
/// (`setMemberPanelChatRoom`). A change starts over without the user's
/// "show it anyway".
pub fn set_members_chat_room(ctx: &Context, room: bool) {
    let was = ctx.data(|d| d.get_temp::<bool>(chat_room_id()).unwrap_or(false));
    if was != room {
        ctx.data_mut(|d| {
            d.insert_temp(chat_room_id(), room);
            d.insert_temp(kept_id(), false);
        });
    }
}

/// The user opened or closed the chat: the list goes back to its fold
/// (`resetMemberPanelOverChat`).
pub fn reset_members_over_chat(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(kept_id(), false));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(sidebar: f32, members: f32) -> Sidebars {
        Sidebars {
            sidebar: Some(sidebar),
            members: Some(members),
            ..Sidebars::default()
        }
    }

    #[test]
    fn fits_like_the_web() {
        // The same cases as sidebarLayout.test.ts, without drawers.
        assert_eq!(
            fit(1440.0, Sidebars::default(), Some(Right::Members)),
            (224.0, 248.0)
        );
        assert_eq!(
            fit(1160.0, chosen(360.0, 360.0), Some(Right::Members)),
            (360.0, 296.0)
        );
        assert_eq!(
            fit(1000.0, chosen(360.0, 360.0), Some(Right::Members)),
            (296.0, 200.0)
        );
        assert_eq!(fit(1000.0, chosen(360.0, 360.0), None), (360.0, 360.0));
        let folded = Sidebars {
            collapsed: true,
            ..chosen(360.0, 360.0)
        };
        assert_eq!(fit(1000.0, folded, Some(Right::Members)), (360.0, 360.0));
        // Never under the minimum.
        assert_eq!(
            fit(600.0, chosen(360.0, 360.0), Some(Right::Members)),
            (200.0, 200.0)
        );
    }

    /// The smallest window at 125 % is 384 points: the rail and both
    /// sidebars at their minimum leave the page nothing, not less.
    #[test]
    fn a_window_narrower_than_the_columns_leaves_the_page_empty() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(384.0, 288.0));
        let (sidebar, members) = fit(screen.width(), Sidebars::default(), Some(Right::Members));
        let columns = Columns {
            sidebar,
            members,
            sidebar_open: sidebar,
            over: false,
            covered: false,
        };
        let page = page_rect(screen, columns, members);
        assert_eq!(page.left(), RAIL_WIDTH + WIDTH_MIN);
        assert_eq!(page.width(), 0.0);
    }

    #[test]
    fn keys_and_drags_like_the_web() {
        use egui::Key;
        assert_eq!(
            edge_key(Side::Channels, Key::ArrowRight, 224.0),
            Some(Some(240.0))
        );
        assert_eq!(
            edge_key(Side::Members, Key::ArrowLeft, 248.0),
            Some(Some(264.0))
        );
        assert_eq!(
            edge_key(Side::Members, Key::ArrowRight, 248.0),
            Some(Some(232.0))
        );
        assert_eq!(
            edge_key(Side::Channels, Key::Home, 300.0),
            Some(Some(WIDTH_MIN))
        );
        assert_eq!(
            edge_key(Side::Channels, Key::End, 300.0),
            Some(Some(WIDTH_MAX))
        );
        assert_eq!(edge_key(Side::Channels, Key::Enter, 300.0), Some(None));
        assert_eq!(edge_key(Side::Channels, Key::A, 300.0), None);
        assert_eq!(drag_width(Side::Channels, 224.0, 40.0), Some(264.0));
        assert_eq!(drag_width(Side::Members, 248.0, 40.0), Some(208.0));
        assert_eq!(drag_width(Side::Channels, 224.0, -30.0), Some(WIDTH_MIN));
        assert_eq!(
            drag_width(Side::Channels, 224.0, COLLAPSE_BELOW - 225.0),
            None
        );
    }

    #[test]
    fn repairs_stored_widths() {
        let s = Sidebars {
            sidebar: Some(f32::NAN),
            members: Some(9000.0),
            collapsed: true,
            chat: Some(9000.0),
            chat_open: true,
            dm_profile: true,
        }
        .sane();
        assert_eq!(s.sidebar, None);
        assert_eq!(s.members, Some(WIDTH_MAX));
        assert!(s.collapsed);
        assert_eq!(s.chat, Some(CHAT_MAX));
        assert!(s.chat_open);
        assert!(s.dm_profile);
    }

    #[test]
    fn the_chat_column_is_kept_with_the_sidebars() {
        let s = Sidebars {
            chat: Some(400.0),
            chat_open: true,
            ..Sidebars::default()
        };
        let stored = serde_json::to_value(s).expect("json");
        assert_eq!(
            stored,
            serde_json::json!({"chat": 400.0, "chat_open": true})
        );
        assert_eq!(serde_json::from_value::<Sidebars>(stored).expect("read"), s);
        // A file of v0.15 knows no chat: closed, at the default width.
        let old: Sidebars =
            serde_json::from_value(serde_json::json!({"sidebar": 300.0})).expect("read");
        assert_eq!((old.chat, old.chat_open), (None, false));
    }

    #[test]
    fn the_chat_is_a_column_while_the_stage_keeps_its_minimum() {
        // The same cases as voiceChatState.test.ts. A window 1280 wide
        // with both sidebars at their defaults leaves a page of 744.
        let (sidebar, members) = fit(1280.0, Sidebars::default(), Some(Right::Members));
        let page = 1280.0 - RAIL_WIDTH - sidebar - members;
        assert_eq!(page, 744.0);
        assert_eq!(chat_layout(page, None, STAGE_MIN), ChatLayout::Panel);
        // The member list's room is enough for the chat (vo21).
        assert_eq!(
            chat_layout(page + members, None, STAGE_MIN),
            ChatLayout::Column {
                chat: CHAT_DEFAULT,
                max: 524.0
            }
        );
        // The chosen width gives way to the stage, not the stage to it.
        assert_eq!(
            chat_layout(1200.0, Some(400.0), STAGE_MIN),
            ChatLayout::Column {
                chat: 400.0,
                max: CHAT_MAX
            }
        );
        assert_eq!(
            chat_layout(900.0, Some(CHAT_MAX), STAGE_MIN),
            ChatLayout::Column {
                chat: 432.0,
                max: 432.0
            }
        );
        assert_eq!(
            chat_layout(STAGE_MIN + CHAT_MIN, None, STAGE_MIN),
            ChatLayout::Column {
                chat: CHAT_MIN,
                max: CHAT_MIN
            }
        );
        // No room for both: the chat takes the stage's place.
        assert_eq!(
            chat_layout(STAGE_MIN + CHAT_MIN - 1.0, None, STAGE_MIN),
            ChatLayout::Panel
        );
    }

    /// Design review F24 (GEL-512), as voiceChatState.test.ts: a busy room
    /// keeps three cameras beside the chat.
    #[test]
    fn a_busy_stage_keeps_three_cameras_beside_the_chat() {
        assert_eq!(stage_min(0, false), STAGE_MIN);
        assert_eq!(stage_min(6, false), STAGE_MIN);
        assert_eq!(stage_min(7, false), STAGE_MIN_BUSY);
        assert_eq!(stage_min(2, true), STAGE_MIN_BUSY);
        assert_eq!(chat_layout(744.0, None, STAGE_MIN_BUSY), ChatLayout::Panel);
        assert_eq!(
            chat_layout(STAGE_MIN_BUSY + CHAT_MIN, None, STAGE_MIN_BUSY),
            ChatLayout::Column {
                chat: CHAT_MIN,
                max: CHAT_MIN
            }
        );
    }

    #[test]
    fn the_chats_edge_moves_and_closes_like_the_web() {
        use egui::Key;
        // The edge is the chat's left one: Left widens.
        assert_eq!(
            chat_edge_key(Key::ArrowLeft, 340.0, 560.0),
            Some(Some(356.0))
        );
        assert_eq!(
            chat_edge_key(Key::ArrowRight, 340.0, 560.0),
            Some(Some(324.0))
        );
        assert_eq!(
            chat_edge_key(Key::ArrowLeft, 340.0, 344.0),
            Some(Some(344.0))
        );
        assert_eq!(chat_edge_key(Key::Home, 340.0, 560.0), Some(Some(CHAT_MIN)));
        assert_eq!(chat_edge_key(Key::End, 340.0, 480.0), Some(Some(480.0)));
        assert_eq!(chat_edge_key(Key::Enter, 340.0, 560.0), Some(None));
        assert_eq!(chat_edge_key(Key::A, 340.0, 560.0), None);
        // An edge with less than a key step of room is left out (F23).
        assert!(!chat_edge_moves(CHAT_MIN + 4.0));
        assert!(!chat_edge_moves(CHAT_MIN + 15.0));
        assert!(chat_edge_moves(CHAT_MIN + KEY_STEP));
        assert!(chat_edge_moves(560.0));
        // A drag to the right narrows, well under the minimum closes.
        assert_eq!(chat_drag_width(340.0, -40.0, 560.0), Some(380.0));
        assert_eq!(chat_drag_width(380.0, 40.0, 560.0), Some(340.0));
        assert_eq!(chat_drag_width(340.0, 60.0, 560.0), Some(CHAT_MIN));
        assert_eq!(chat_drag_width(340.0, -400.0, 480.0), Some(480.0));
        assert_eq!(
            chat_drag_width(340.0, 340.0 - CHAT_CLOSE_BELOW + 1.0, 560.0),
            None
        );
    }

    #[test]
    fn the_column_is_remembered_and_the_panel_is_one_channels() {
        let ctx = Context::default();
        let (lobby, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let column = ChatLayout::Column {
            chat: 340.0,
            max: 560.0,
        };
        assert!(!chat_shown(&ctx, lobby, column));
        set_chat_shown(&ctx, lobby, column, true);
        // Open beside every voice channel's stage, and kept (the
        // platform writes `sidebars` to the state file).
        assert!(chat_shown(&ctx, other, column));
        assert!(sidebars(&ctx).chat_open);
        // The panel is another matter: a narrow window opens a voice
        // channel on its stage.
        assert!(!chat_shown(&ctx, lobby, ChatLayout::Panel));
        set_chat_shown(&ctx, lobby, ChatLayout::Panel, true);
        assert!(chat_shown(&ctx, lobby, ChatLayout::Panel));
        assert!(!chat_shown(&ctx, other, ChatLayout::Panel));
        set_chat_shown(&ctx, lobby, ChatLayout::Panel, false);
        assert!(!chat_shown(&ctx, lobby, ChatLayout::Panel));
        assert!(sidebars(&ctx).chat_open);
        set_chat_shown(&ctx, lobby, column, false);
        assert!(!sidebars(&ctx).chat_open);
        set_chat_width(&ctx, Some(9000.0));
        assert_eq!(sidebars(&ctx).chat, Some(CHAT_MAX));
        set_chat_width(&ctx, None);
        assert_eq!(sidebars(&ctx).chat, None);
    }
}
