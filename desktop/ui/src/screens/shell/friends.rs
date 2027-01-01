//! `/d/friends` (#563): "Leute". Who asks for something, who is in a call,
//! who is online, who is not: one list in that order, with the way to each.

use std::time::Duration;

use egui::{Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    Declined, DirectMessage, Friend, FriendAction, FriendPerson, OpState, PersonCall,
    PresenceStatus, Undo,
};
use gelabber_i18n::{chat as chat_texts, friends as t, voice as voice_texts};
use uuid::Uuid;

use super::active_calls::Rooms;
use super::common::{self, line, paint_mid};
use super::overlays::{self, Question};
use super::person_menu::{Person, Surface};
use super::row_menu::{self, Owner};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::server_settings::roles;
use crate::screens::settings::controls;
use crate::screens::voice::{entry, session};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{
    Avatar, AvatarFrame, AvatarSize, Button, Glide, IconButton, TextField, empty, framed,
    hairline_h, load_error, menu, unfold,
};

/// The page body's width (`.friends-page__body`).
const MEASURE: f32 = 640.0;
const ROW: f32 = 56.0;
/// From one line of a row to the next.
const LINE: f32 = 19.0;
/// The least a name keeps beside the row's buttons; with less, they stand
/// under it.
const NAME_MIN: f32 = 150.0;
/// The search field of the page's header.
const SEARCH: f32 = 220.0;
/// Under this width the header's button is its icon alone.
const NARROW: f32 = 600.0;
/// The list is read again this often while it is on screen: online dots
/// come with the list, not live.
const REFRESH: Duration = Duration::from_secs(60);

/// The page's state for one visit (GEL-285): forgotten once another page
/// was shown, so the next visit searches afresh.
#[derive(Clone, Default)]
struct Visit {
    query: String,
    /// The pass the page was last drawn in.
    pass: u64,
}

fn visit_id() -> Id {
    Id::unique("friends-visit")
}

/// This visit's state: a new one unless the page was drawn in the pass
/// before.
fn visit(ctx: &egui::Context) -> Visit {
    let pass = ctx.cumulative_pass_nr();
    let visit = ctx
        .data(|d| d.get_temp::<Visit>(visit_id()))
        .filter(|v| v.pass + 1 >= pass)
        .unwrap_or_default();
    Visit { pass, ..visit }
}

/// Online on the friend list: online, idle or do not disturb. An invisible
/// friend comes without a status, as an offline one.
fn is_online(friend: &Friend) -> bool {
    matches!(
        friend.status,
        Some(PresenceStatus::Online | PresenceStatus::Idle | PresenceStatus::Dnd)
    )
}

/// Whether `friend`'s name or username holds `query`, whatever the case. A
/// leading `@` searches usernames, as the rows write them.
pub(super) fn matches(friend: &Friend, query: &str) -> bool {
    person_matches(&friend.user, query)
}

fn person_matches(person: &FriendPerson, query: &str) -> bool {
    let handle = query.trim();
    let handle = handle.strip_prefix('@').unwrap_or(handle);
    roles::matches(&person.name, query) || roles::matches(&person.username, handle)
}

/// The line under a friend's name: the username, then what the group and
/// the dot do not say in words: away or do not disturb, and the status.
fn friend_line(friend: &Friend) -> String {
    let handle = format!("@{}", friend.user.username);
    let status = gelabber_client::status_line(
        friend.status_emoji.as_deref(),
        friend.status_text.as_deref(),
    );
    let presence = match friend.status {
        Some(PresenceStatus::Idle) => Some(t::status_idle()),
        Some(PresenceStatus::Dnd) => Some(t::status_dnd()),
        _ => None,
    };
    [Some(handle.as_str()), presence, status.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reads `op` again once it is older than [`REFRESH`] on this page.
pub(super) fn refresh(ui: &Ui, key: &'static str, load: impl FnOnce()) {
    let id = Id::unique(("friends-loaded", key));
    let now = ui.input(|i| i.time);
    let last = ui.data(|d| d.get_temp::<f64>(id));
    let left = last.map_or(0.0, |at| at + REFRESH.as_secs_f64() - now);
    let left = if left <= 0.0 {
        ui.data_mut(|d| d.insert_temp(id, now));
        load();
        REFRESH.as_secs_f64()
    } else {
        left
    };
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(left));
}

/// Everyone the page shows, by group.
struct People {
    /// Friend requests, then message requests; those just declined too,
    /// while they fold away.
    asking: Vec<Asking>,
    /// Friends in a call the user may see, room by room.
    calling: Vec<(Friend, PersonCall)>,
    online: Vec<Friend>,
    offline: Vec<Friend>,
    /// The calls without a friend in them.
    rooms: Rooms,
}

enum Asking {
    Friend(FriendPerson),
    Message(Box<DirectMessage>),
}

impl Asking {
    fn declined(&self) -> Declined {
        match self {
            Self::Friend(person) => Declined::Friend(person.id),
            Self::Message(dm) => Declined::Message(dm.id),
        }
    }
}

impl People {
    /// `None` until the friend list is there; the requests to write show
    /// without it once it failed.
    fn read(ui: &Ui, app: &AppCtx, query: &str) -> Option<Self> {
        let mut people = app.client.with_state(|s| {
            let failed = matches!(s.op("friends"), Some(OpState::Failed(_)));
            if s.friends.is_none() && !failed {
                return None;
            }
            let list = s.friends.iter();
            let mut asking: Vec<Asking> = list
                .clone()
                .flat_map(|list| &list.incoming)
                .filter(|r| person_matches(&r.user, query))
                .map(|r| Asking::Friend(r.user.clone()))
                .collect();
            asking.extend(
                s.dm_requests
                    .iter()
                    .flatten()
                    .filter(|dm| roles::matches(dm.peer.shown_name(), query))
                    .map(|dm| Asking::Message(Box::new(dm.clone()))),
            );
            let mut people = Self {
                asking,
                calling: Vec::new(),
                online: Vec::new(),
                offline: Vec::new(),
                rooms: Rooms::default(),
            };
            for friend in list
                .flat_map(|list| &list.friends)
                .filter(|f| matches(f, query))
            {
                match s.person_call(friend.user.id) {
                    Some(call) => people.calling.push((friend.clone(), call)),
                    None if is_online(friend) => people.online.push(friend.clone()),
                    None => people.offline.push(friend.clone()),
                }
            }
            Some(people)
        })?;
        people
            .calling
            .sort_by_key(|(_, call)| (call.server, call.channel));
        if query.trim().is_empty() {
            let shown: Vec<(Uuid, Uuid)> = people
                .calling
                .iter()
                .map(|(_, call)| (call.server, call.channel))
                .collect();
            people.rooms = Rooms::read(ui, app, &shown);
        }
        Some(people)
    }

    fn is_empty(&self) -> bool {
        self.asking.is_empty()
            && self.calling.is_empty()
            && self.online.is_empty()
            && self.offline.is_empty()
            && self.rooms.is_empty()
    }
}

pub fn friends_page(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    crate::gradient::paint_page(ui.painter(), rect);
    refresh(ui, "friends", || app.client.load_friends());
    refresh(ui, "dm_requests", || app.client.load_dm_requests());
    app.client.load_calls(None);
    controls::titled(ui, rect, t::people());
    let mut visit = visit(ui.ctx());
    let (friends_failed, requests_known, requests_failed) = app.client.with_state(|s| {
        let failed = |key| matches!(s.op(key), Some(OpState::Failed(_)));
        (
            s.friends.is_none() && failed("friends"),
            s.dm_requests.is_some(),
            s.dm_requests.is_none() && failed("dm_requests"),
        )
    });
    // Nobody is there only once both lists say so.
    let people = People::read(ui, app, &visit.query)
        .filter(|people| requests_known || requests_failed || !people.is_empty());
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let nobody = people.as_ref().is_some_and(People::is_empty);
    let searching = !visit.query.trim().is_empty();
    // With nobody to search, the page's middle says what to do.
    let bare = nobody && !searching && !requests_failed && !friends_failed;
    header_tools(ui, app, rect, &mut visit.query, bare);

    if bare {
        let add = vec![Button::new(t::add_open()).primary()];
        if empty(ui, body, t::list_empty(), add).is_some() {
            super::add_friend::open(ui.ctx());
        }
    } else if nobody && searching {
        let sentence = t::search_empty(visit.query.trim());
        let clear = vec![Button::new(gelabber_i18n::discovery::search_clear())];
        if empty(ui, body, &sentence, clear).is_some() {
            visit.query.clear();
        }
    } else {
        let inset = if rect.width() < NARROW {
            space::S4
        } else {
            space::S6
        };
        let width = (body.width() - 2.0 * inset).min(MEASURE);
        controls::scroll(ui, body, "friends-page", None, |ui| {
            ui.add_space(space::S4);
            ui.horizontal(|ui| {
                ui.add_space(inset);
                controls::column(ui, width, |ui| {
                    if requests_failed && load_error(ui, t::requests_load_failed(), false) {
                        app.client.load_dm_requests();
                    }
                    if friends_failed && load_error(ui, t::list_load_failed(), false) {
                        app.client.load_friends();
                    }
                    match people {
                        Some(people) => groups(ui, app, people, width),
                        None => crate::widgets::skeleton::main(
                            ui,
                            Rect::from_min_size(ui.cursor().min, vec2(width, 240.0)),
                            crate::widgets::skeleton::Kind::List,
                            Id::unique("friends-skeleton"),
                        ),
                    }
                    ui.add_space(space::S6);
                });
            });
        });
    }
    ui.data_mut(|d| d.insert_temp(visit_id(), visit));
}

/// The search, "Freund hinzufügen" and the menu at the header's end; only
/// the menu on a `bare` page.
fn header_tools(ui: &mut Ui, app: &mut AppCtx, page: Rect, query: &mut String, bare: bool) {
    enum More {
        Sent,
        Blocked,
    }
    let y = page.top() + 8.0;
    let mut right = page.right() - space::S3;
    let mut place = |width: f32| {
        let at = Rect::from_min_size(pos2(right - width, y), vec2(width, control::MD));
        right = at.left() - space::S2;
        at
    };
    let more_at = place(control::MD);
    // Read left to right: the search, the button, the menu.
    let mut tools = ui.new_child(UiBuilder::new().max_rect(page).id_salt("people-tools"));
    if !bare {
        let label = t::add_open();
        let wide = page.width() >= NARROW;
        let button = Button::new(label).icon(Icon::UserPlus);
        let add_at = place(if wide {
            button.natural_width(ui)
        } else {
            control::MD
        });
        let title = page.left() + crate::screens::layout::HEADER_LEAD + 20.0 + 64.0;
        let room = (add_at.left() - space::S2 - title).min(SEARCH);
        let search_at = place(room);
        let mut field = tools.new_child(UiBuilder::new().max_rect(search_at).id_salt("search"));
        TextField::new("friends-search", query)
            .name(t::search_label())
            .placeholder(chat_texts::pane_search_placeholder())
            .char_limit(64)
            .show(&mut field);
        let pressed = if wide {
            tools.put(add_at, button)
        } else {
            tools.add(
                IconButton::new(Icon::UserPlus, label)
                    .secondary()
                    .at(add_at),
            )
        };
        if pressed.clicked() {
            super::add_friend::open(ui.ctx());
        }
    }
    let more = tools.add(IconButton::new(Icon::More, chat_texts::row_more_label()).at(more_at));
    let picked = menu(ui, &more, |ui| {
        let sent = menu::entry(ui, None, t::sent_title()).clicked();
        let blocked = menu::entry(ui, None, t::blocked_link()).clicked();
        match (sent, blocked) {
            (true, _) => Some(More::Sent),
            (_, true) => Some(More::Blocked),
            _ => None,
        }
    });
    match picked {
        Some(More::Sent) => super::add_friend::open_sent(ui.ctx()),
        Some(More::Blocked) => app
            .nav
            .navigate(&crate::route::Route::Settings(Some("blocked".into())).path()),
        None => {}
    }
}

fn groups(ui: &mut Ui, app: &mut AppCtx, people: People, width: f32) {
    let list = Id::unique("people");
    let declined = app.client.with_state(|s| s.declined.clone());
    let fold = |request: Declined| list.with(("fold", format!("{request:?}")));
    let folding = people.asking.iter().any(|asking| {
        let request = asking.declined();
        let t = unfold::openness(ui.ctx(), fold(request), !declined.contains(&request));
        t > 0.0 && t < 1.0
    });
    let glide = Glide::new(ui, list, folding);
    if !people.asking.is_empty() {
        let open = people
            .asking
            .iter()
            .any(|asking| !declined.contains(&asking.declined()));
        unfold(ui, list.with("requests"), open, |ui| {
            section_title(ui, t::group_requests());
            for asking in &people.asking {
                let request = asking.declined();
                unfold(ui, fold(request), !declined.contains(&request), |ui| {
                    match asking {
                        // The key of the friend's row: accepted, it glides
                        // to its new group.
                        Asking::Friend(person) => glide.row(ui, person.id, |ui| {
                            friend_request(ui, app, person, width);
                        }),
                        Asking::Message(dm) => {
                            glide.row(ui, dm.id, |ui| message_request(ui, app, dm, width))
                        }
                    }
                });
            }
            ui.add_space(space::S5);
        });
    }
    if !people.calling.is_empty() || !people.rooms.is_empty() {
        glide.row(ui, "calls", |ui| section_title(ui, t::group_calls()));
        for (friend, call) in &people.calling {
            glide.row(ui, friend.user.id, |ui| {
                friend_row(ui, app, friend, Some(call), width);
            });
        }
        glide.row(ui, "rooms", |ui| people.rooms.show(ui, app, width));
        ui.add_space(space::S5);
    }
    for (key, title, friends) in [
        ("online", t::status_online(), &people.online),
        ("offline", t::group_offline(), &people.offline),
    ] {
        if friends.is_empty() {
            continue;
        }
        glide.row(ui, key, |ui| section_title(ui, title));
        for friend in friends {
            glide.row(ui, friend.user.id, |ui| {
                friend_row(ui, app, friend, None, width);
            });
        }
        ui.add_space(space::S5);
    }
}

pub(super) fn section_title(ui: &mut Ui, title: &str) {
    let c = Theme::of(ui.ctx()).c;
    let block = Block::single(ui, title, text::META.weight(650.0), c.muted);
    let (rect, response) =
        ui.allocate_exact_size(vec2(block.width(), block.height() + 6.0), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Heading, title);
    block.paint(ui.painter(), rect.min);
}

/// Who a [`person_row`] shows.
#[derive(Default)]
pub(crate) struct RowPerson<'a> {
    pub id: Uuid,
    pub name: &'a str,
    /// The name's font and colour (GEL-82); plain for a request to write
    /// and someone blocked.
    pub style: gelabber_client::PersonStyle,
    pub avatar_url: Option<&'a str>,
    /// Around the avatar (GEL-335).
    pub frame: Option<AvatarFrame>,
    pub presence: Option<crate::widgets::Presence>,
    /// The line under the name ("@lena").
    pub under: Option<&'a str>,
    /// A third line, under `under`: a request's time and servers (GEL-318).
    /// The row grows by a line.
    pub note: Option<&'a str>,
    /// The row and its avatar take clicks: [`Hit::Row`], [`Hit::Avatar`].
    pub clickable: bool,
}

/// What a click on a [`person_row`] hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    /// The button at this index.
    Button(usize),
    /// The icon at this index, there.
    Icon(usize, Rect, Id),
    /// The row outside its buttons and avatar.
    Row,
    Avatar,
    /// The row's menu, asked for with the right button.
    Menu(Rect),
}

/// One person's row: avatar, name, the lines under it, then `icons`, which
/// show under the pointer and with the focus, and `buttons`. Returns what a
/// click hit.
pub(crate) fn person_row(
    ui: &mut Ui,
    app: &AppCtx,
    person: &RowPerson<'_>,
    icons: Vec<IconButton<'_>>,
    buttons: Vec<Button<'_>>,
    width: f32,
) -> Option<Hit> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let details: Vec<&str> = [person.under, person.note].into_iter().flatten().collect();
    let lines = if person.note.is_some() {
        ROW + LINE
    } else {
        ROW
    };
    let widths: Vec<f32> = buttons.iter().map(|b| b.natural_width(ui)).collect();
    let actions =
        icons.len() as f32 * control::SM + widths.iter().map(|w| w + space::S2).sum::<f32>();
    let left = 36.0 + space::S3;
    let stacked = !buttons.is_empty() && width - left - actions < NAME_MIN;
    let height = if stacked {
        lines + control::SM + space::S1
    } else {
        lines
    };
    let sense = if person.clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, row) = ui.allocate_exact_size(vec2(width, height), sense);
    let head = Rect::from_min_size(rect.min, vec2(width, lines));
    let over = ui.rect_contains_pointer(rect);
    let mut clicked = None;
    if person.clickable {
        let around = rect.expand2(vec2(space::S2, 0.0));
        crate::widgets::announce(&row, egui::Role::Button, person.name);
        let fill = crate::widgets::eased(
            ui.ctx(),
            row.id.with("fill"),
            over,
            egui::Color32::TRANSPARENT,
            c.hover,
        );
        common::fill(ui.painter(), around, theme.radius.sm, fill);
        common::focus_visible(ui, &row, around, theme.radius.sm);
        if row.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if row.clicked() {
            clicked = Some(Hit::Row);
        } else if row.secondary_clicked() {
            let at = row.interact_pointer_pos().unwrap_or(rect.center());
            clicked = Some(Hit::Menu(Rect::from_min_size(at, Vec2::ZERO)));
        }
    }
    let avatar = Rect::from_min_size(pos2(rect.left(), head.center().y - 18.0), Vec2::splat(36.0));
    let picture = Avatar::new(Some(person.id), person.name)
        .image(person.avatar_url, app.images)
        .size(AvatarSize::Md)
        .presence(person.presence)
        .ring(c.bg);
    framed(ui, avatar, person.frame, c.bg, || picture.paint(ui, avatar));
    if person.clickable {
        let at = ui.interact(avatar, row.id.with("avatar"), Sense::click());
        let label = gelabber_i18n::members::profile_title(person.name);
        crate::widgets::announce(&at, egui::Role::Button, &label);
        if at.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if at.clicked() {
            clicked = Some(Hit::Avatar);
        }
    }

    let mid = if stacked {
        rect.bottom() - space::S1 - control::SM / 2.0
    } else {
        head.center().y
    };
    let mut x = rect.right() - actions;
    let text_right = if stacked { rect.right() } else { x };
    if !icons.is_empty() {
        // Always there for the keyboard and screen readers.
        let focused = row.id.with("icon-focus");
        let show = over || ui.data(|d| d.get_temp(focused)).unwrap_or(false);
        let shown = crate::widgets::motion::toggled(ui.ctx(), row.id.with("icons"), show);
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("row-icons"));
        child.multiply_opacity(shown);
        let mut focus = false;
        for (i, icon) in icons.into_iter().enumerate() {
            let at =
                Rect::from_min_size(pos2(x, mid - control::SM / 2.0), Vec2::splat(control::SM));
            let response = child.add(icon.size(control::SM).at(at));
            focus |= response.has_focus();
            if response.clicked() {
                clicked = Some(Hit::Icon(i, at, response.id));
            }
            x = at.right();
        }
        ui.data_mut(|d| d.insert_temp(focused, focus));
    }
    for (i, (button, w)) in buttons.into_iter().zip(widths).enumerate() {
        x += space::S2;
        let at = Rect::from_min_size(pos2(x, mid - control::SM / 2.0), vec2(w, control::SM));
        if ui.put(at, button).clicked() {
            clicked = Some(Hit::Button(i));
        }
        x = at.right();
    }

    let left = rect.left() + left;
    let room = (text_right - space::S2 - left).max(0.0);
    let styled = gelabber_client::NameStyle::personal(&person.style);
    let name = crate::name::Name::new(ui, &styled, text::BODY.weight(600.0)).line(
        ui,
        person.name,
        c.text,
        room,
    );
    // The name, and each line under it a line further down: together
    // centred on the row.
    let name_y = head.center().y - 9.0 * details.len() as f32;
    paint_mid(ui.painter(), &name, left, name_y);
    for (i, under) in details.into_iter().enumerate() {
        let y = name_y + LINE * (i + 1) as f32;
        let detail = line(ui, under, text::META, c.muted, room);
        paint_mid(ui.painter(), &detail, left, y);
        let at = Rect::from_min_size(pos2(left, y - 9.0), detail.size());
        let read = ui.interact(at, ui.scope_id().with(("under", under)), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, under);
    }
    clicked
}

pub(super) fn pending_op(app: &AppCtx, key: &str) -> bool {
    app.client
        .with_state(|s| matches!(s.op(key), Some(OpState::Pending)))
}

/// A friend, with the way into the `call` they are in.
fn friend_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    friend: &Friend,
    call: Option<&PersonCall>,
    width: f32,
) {
    let user = friend.user.id;
    let under = match call {
        Some(call) => format!("{}, {}", call.server_name, call.channel_name),
        None => friend_line(friend),
    };
    let watch: Vec<Uuid> = call.filter(|c| c.live).map(|_| user).into_iter().collect();
    let way = call.map(|call| {
        let (entry, label) = entry::entry(app, call.server, call.channel, &watch);
        (call, entry, label)
    });
    let opening = pending_op(app, "dm");
    let icons = vec![
        IconButton::new(Icon::Chat, t::action_message()).disabled(opening),
        IconButton::new(Icon::Phone, voice_texts::call_start())
            .disabled(opening || !may_call(app, user)),
        IconButton::new(Icon::More, chat_texts::row_more_label()),
    ];
    let buttons = way
        .iter()
        .map(|(_, _, label)| Button::new(label).small())
        .collect();
    let person = RowPerson {
        id: user,
        name: &friend.user.name,
        style: friend.user.style.clone(),
        avatar_url: friend.user.avatar_url.as_deref(),
        frame: AvatarFrame::styled(&friend.frame),
        presence: Some(common::presence(
            friend.status.unwrap_or(PresenceStatus::Offline),
        )),
        under: Some(&under),
        note: None,
        clickable: true,
    };
    let options = |ctx: &egui::Context, at: Rect, opener: Option<Id>| {
        let person = Person::new(user, friend.user.name.as_str(), Surface::Dm);
        row_menu::open(ctx, Owner::Person(Box::new(person)), at, opener);
    };
    match person_row(ui, app, &person, icons, buttons, width) {
        Some(Hit::Icon(0, ..) | Hit::Row) if !opening => message(app, user),
        Some(Hit::Icon(1, ..)) => start_call(ui.ctx(), app, user),
        Some(Hit::Icon(2, at, opener)) => options(ui.ctx(), at, Some(opener)),
        Some(Hit::Menu(at)) => options(ui.ctx(), at, None),
        Some(Hit::Avatar) => overlays::open_user(ui.ctx(), user),
        Some(Hit::Button(_)) => {
            if let Some((call, entry, _)) = way {
                entry::enter(ui.ctx(), app, entry, call.server, call.channel, &watch);
            }
        }
        _ => {}
    }
}

/// "Nachricht": the known DM, else open one and go there.
pub(crate) fn message(app: &mut AppCtx, user: Uuid) {
    let known = app.client.with_state(|s| s.dm_with(user).map(|d| d.id));
    match known {
        Some(dm) => app.nav.navigate(&format!("/d/{dm}")),
        None => app.client.start_dm(user),
    }
}

/// Whether "Anrufen" can go to a friend: into the known conversation if it
/// takes calls, else into the one it opens.
pub(crate) fn may_call(app: &AppCtx, user: Uuid) -> bool {
    app.client
        .with_state(|s| s.dm_with(user).is_none_or(|dm| s.callable(dm.id)))
}

fn calling_id() -> Id {
    Id::unique("gelabber-friend-calling")
}

/// "Anrufen": opens the conversation and calls there, once it is known.
pub(crate) fn start_call(ctx: &egui::Context, app: &mut AppCtx, user: Uuid) {
    message(app, user);
    ctx.data_mut(|d| d.insert_temp(calling_id(), user));
    ctx.request_repaint();
}

/// What the page started and finishes on any page: a call into a
/// conversation that had to be opened, a conversation whose request was
/// accepted, and a declined request once nobody can undo it.
pub(super) fn settle(ctx: &egui::Context, app: &mut AppCtx) {
    if let Some(user) = ctx.data(|d| d.get_temp::<Uuid>(calling_id())) {
        let (dm, opening) = app.client.with_state(|s| {
            let dm = s.dm_with(user).map(|dm| (dm.id, s.callable(dm.id)));
            (dm, matches!(s.op("dm"), Some(OpState::Pending)))
        });
        if dm.is_some() || !opening {
            ctx.data_mut(|d| d.remove::<Uuid>(calling_id()));
        }
        if let Some((dm, true)) = dm {
            session::call(ctx, app, dm);
        }
    }
    open_accepted(ctx, app);
    let waiting = app.client.with_state(|s| {
        let sent = |request: &Declined| {
            let op = match request {
                Declined::Friend(user) => FriendAction::Decline.op(*user),
                Declined::Message(dm) => format!("dm_decline:{dm}"),
            };
            matches!(s.op(&op), Some(OpState::Pending))
        };
        let waiting = s.declined.iter().filter(|request| !sent(request));
        waiting.copied().collect::<Vec<_>>()
    });
    for request in waiting {
        if !app.toasts.offers(&Undo::Declined(request)) {
            app.client.send_decline(request);
        }
    }
}

/// "Ablehnen": the row folds, and the answer goes out when the notice with
/// "Rückgängig" has gone.
fn decline(app: &mut AppCtx, request: Declined) {
    app.client.hold_declined(request);
    app.toasts
        .undoable(t::requests_declined(), Undo::Declined(request));
}

/// "Ablehnen" and "Annehmen".
fn answers(accepting: bool) -> Vec<Button<'static>> {
    vec![
        Button::new(t::action_decline()).small().ghost(),
        Button::new(t::action_accept()).small().disabled(accepting),
    ]
}

fn friend_request(ui: &mut Ui, app: &mut AppCtx, person: &FriendPerson, width: f32) {
    let row = RowPerson {
        id: person.id,
        name: &person.name,
        style: person.style.clone(),
        avatar_url: person.avatar_url.as_deref(),
        under: Some(t::wants_friend()),
        clickable: true,
        ..RowPerson::default()
    };
    let accepting = pending_op(app, &FriendAction::Accept.op(person.id));
    match person_row(ui, app, &row, Vec::new(), answers(accepting), width) {
        Some(Hit::Button(0)) => decline(app, Declined::Friend(person.id)),
        Some(Hit::Button(_)) => app.client.friend_action(FriendAction::Accept, person.id),
        Some(Hit::Row | Hit::Avatar) => overlays::open_user(ui.ctx(), person.id),
        _ => {}
    }
}

fn message_request(ui: &mut Ui, app: &mut AppCtx, dm: &DirectMessage, width: f32) {
    let (text, meta) = request_lines(app, dm);
    let row = RowPerson {
        id: dm.peer.id,
        name: dm.peer.shown_name(),
        avatar_url: dm.peer.avatar_url.as_deref(),
        under: text.as_deref().or(meta.as_deref()),
        note: text.as_ref().and(meta.as_deref()),
        clickable: true,
        ..RowPerson::default()
    };
    let accepting = pending_op(app, &format!("dm_accept:{}", dm.id));
    match person_row(ui, app, &row, Vec::new(), answers(accepting), width) {
        Some(Hit::Button(0)) => decline(app, Declined::Message(dm.id)),
        Some(Hit::Button(_)) => {
            accept(app, dm);
            ui.data_mut(|d| {
                d.get_temp_mut_or_default::<Vec<Uuid>>(accepting_id())
                    .push(dm.id)
            });
        }
        Some(Hit::Row) => app.nav.navigate(&format!("/d/{}", dm.id)),
        Some(Hit::Avatar) => overlays::open_user(ui.ctx(), dm.peer.id),
        _ => {}
    }
}

/// What a request's row says under the name (GEL-318): the start of its
/// first message, and the time of that message with the servers both are
/// on.
fn request_lines(app: &AppCtx, dm: &DirectMessage) -> (Option<String>, Option<String>) {
    let first = dm.first_message.as_ref();
    let text = first.and_then(|first| {
        let (me, channels) = app.client.with_state(|s| {
            let me = s.me().map(|u| (u.id, u.name.clone()));
            (
                me.unwrap_or_default(),
                crate::screens::chat::mentions::known_channels(s),
            )
        });
        let reader = super::dm_sidebar::Reader {
            id: me.0,
            name: &me.1,
            channels: &channels,
        };
        super::dm_sidebar::message_text(&[(dm.peer.id, dm.peer.shown_name())], first, &reader)
    });
    let now = app.client.http().server_now();
    let when =
        first.map(|first| crate::screens::chat::time::format_list_time(first.created_at, now));
    let names: Vec<&str> = dm.shared_servers.iter().map(|s| s.name.as_str()).collect();
    let via = (!names.is_empty())
        .then(|| t::requests_via(&names, dm.shared_server_count.unwrap_or(names.len())));
    let meta = [when, via]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    (text, Some(meta).filter(|m| !m.is_empty()))
}

/// Takes a message request, and the same person's friend request with it.
fn accept(app: &AppCtx, dm: &DirectMessage) {
    app.client.accept_dm_request(dm.id);
    let asks = app.client.with_state(|s| {
        s.friends
            .as_ref()
            .is_some_and(|list| list.relation(dm.peer.id) == gelabber_client::Relation::Incoming)
    });
    if asks {
        app.client.friend_action(FriendAction::Accept, dm.peer.id);
    }
}

/// The requests accepted from the list (GEL-318): each opens once the
/// server took the answer; one that failed stays in the list.
fn accepting_id() -> Id {
    Id::unique("gelabber-requests-accepting")
}

/// Opens the conversation of a request accepted from the list.
fn open_accepted(ctx: &egui::Context, app: &mut AppCtx) {
    let mut accepting: Vec<Uuid> = ctx.data(|d| d.get_temp(accepting_id())).unwrap_or_default();
    if accepting.is_empty() {
        return;
    }
    accepting.retain(|id| {
        let key = format!("dm_accept:{id}");
        match app.client.with_state(|s| s.op(&key).cloned()) {
            Some(OpState::Pending) => true,
            Some(OpState::Done) => {
                app.client.clear_op(key);
                app.nav.navigate(&format!("/d/{id}"));
                false
            }
            _ => false,
        }
    });
    ctx.data_mut(|d| d.insert_temp(accepting_id(), accepting));
}

/// The bar instead of the composer while the peer's request waits: its
/// words, then accept, decline and block, which stand under them where the
/// row is too narrow.
struct Bar<'a> {
    words: Block,
    buttons: [(Button<'a>, f32); 3],
    stacked: bool,
}

/// Around the bar's content.
const BAR_PAD: Vec2 = vec2(space::S4, space::S3);
/// Under this width the bar's buttons stand under its words.
const BAR_BESIDE: f32 = 600.0;

impl Bar<'static> {
    fn new(ui: &Ui, app: &AppCtx, dm: &DirectMessage, width: f32) -> Self {
        let busy = |key: String| pending_op(app, &key);
        let buttons = [
            Button::new(t::action_accept())
                .primary()
                .disabled(busy(format!("dm_accept:{}", dm.id))),
            Button::new(t::action_decline())
                .ghost()
                .disabled(busy(format!("dm_decline:{}", dm.id))),
            // Blocking from here too (#565), asked first as in the profile.
            Button::new(gelabber_i18n::blocks::action_block())
                .ghost()
                .disabled(busy(format!("block:{}", dm.peer.id))),
        ];
        let buttons = buttons.map(|b| {
            let width = b.natural_width(ui);
            (b, width)
        });
        let inner = width - 2.0 * BAR_PAD.x;
        let row = buttons.iter().map(|(_, w)| w + space::S2).sum::<f32>();
        let stacked = width < BAR_BESIDE;
        let room = if stacked {
            inner
        } else {
            inner - row - space::S2
        };
        let words = Block::wrapped(
            ui,
            &t::bar_incoming(dm.peer.shown_name()),
            text::BODY.line_height(1.5),
            Theme::of(ui.ctx()).c.text,
            room.max(80.0),
        );
        Self {
            words,
            buttons,
            stacked,
        }
    }

    fn height(&self) -> f32 {
        let content = if self.stacked {
            self.words.height() + space::S2 + control::MD
        } else {
            self.words.height().max(control::MD)
        };
        content + 2.0 * BAR_PAD.y
    }
}

/// How tall [`incoming_bar`] is on a page `width` wide.
pub fn incoming_bar_height(ui: &Ui, app: &AppCtx, dm: &DirectMessage, width: f32) -> f32 {
    Bar::new(ui, app, dm, width).height()
}

pub fn incoming_bar(ui: &mut Ui, app: &mut AppCtx, rect: Rect, dm: &DirectMessage) {
    let theme = Theme::of(ui.ctx());
    crate::gradient::paint_page(ui.painter(), rect);
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.top());
    let inner = rect.shrink2(BAR_PAD);
    let bar = Bar::new(ui, app, dm, rect.width());
    let row = bar.buttons.iter().map(|(_, w)| w + space::S2).sum::<f32>() - space::S2;
    let (words_y, mut x, y) = if bar.stacked {
        (inner.top(), inner.left(), inner.bottom() - control::MD)
    } else {
        let mid = inner.center().y;
        (
            mid - bar.words.height() / 2.0,
            inner.right() - row,
            mid - control::MD / 2.0,
        )
    };
    let words_at = Rect::from_min_size(pos2(inner.left(), words_y), bar.words.size());
    bar.words.paint(ui.painter(), words_at.min);
    let said = ui.interact(
        words_at,
        Id::unique(("incoming-bar", dm.id)),
        Sense::hover(),
    );
    let words = t::bar_incoming(dm.peer.shown_name());
    crate::widgets::announce(&said, egui::Role::Label, &words);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let pressed = bar.buttons.map(|(button, width)| {
        let at = Rect::from_min_size(pos2(x, y), vec2(width, control::MD));
        x = at.right() + space::S2;
        child.put(at, button).clicked()
    });
    match pressed {
        [true, _, _] => accept(app, dm),
        [_, true, _] => {
            decline(app, Declined::Message(dm.id));
            app.nav.navigate(&crate::route::Route::Friends.path());
        }
        [_, _, true] => {
            overlays::ask(ui.ctx(), Question::block(dm.peer.id, dm.peer.shown_name()));
        }
        _ => {}
    }
}

/// The note above the composer while the user's own request may take
/// more messages. After the last one the composer itself says to wait
/// (GEL-318).
pub fn outgoing_note(dm: &DirectMessage) -> Option<String> {
    let request = dm.request.filter(|r| !r.incoming && r.remaining > 0)?;
    Some(t::bar_outgoing(dm.peer.shown_name(), request.remaining))
}

#[cfg(test)]
mod lists {
    use super::*;

    fn friend(name: &str, status: Option<&str>, status_text: Option<&str>) -> Friend {
        serde_json::from_value(serde_json::json!({
            "user": {"id": Uuid::new_v4(), "name": name,
                     "username": name.to_lowercase(), "avatar_url": null},
            "since": "2026-01-01T00:00:00Z",
            "status": status,
            "status_text": status_text,
        }))
        .expect("friend")
    }

    /// GEL-285: online, idle and do not disturb count as online; offline
    /// and no status (invisible) do not.
    #[test]
    fn who_counts_as_online() {
        for (status, online) in [
            (Some("o"), true),
            (Some("i"), true),
            (Some("d"), true),
            (Some("x"), false),
            (None, false),
        ] {
            assert_eq!(
                is_online(&friend("Mia", status, None)),
                online,
                "{status:?}"
            );
        }
    }

    /// The search finds a part of the name or the username, in any case and
    /// without accents (GEL-1043).
    #[test]
    fn the_search_finds_names_and_usernames() {
        let mut mia = friend("Mia Ömer", None, None);
        mia.user.username = "mia.k".into();
        for found in ["", " IA ", "ia.K", "@mia", "öm", "om"] {
            assert!(matches(&mia, found), "{found:?}");
        }
        for not in ["zz", "@ömer"] {
            assert!(!matches(&mia, not), "{not:?}");
        }
    }

    /// The window sleeps between two reads: each frame asks to be woken for
    /// the next one, however many frames came in between.
    #[test]
    fn the_page_wakes_for_its_next_read() {
        let ctx = egui::Context::default();
        let reads = std::cell::Cell::new(0);
        let frame = |time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                refresh(ui, "test", || reads.set(reads.get() + 1));
            });
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        // The first frames of a context ask for one more.
        frame(0.0);
        frame(1.0);
        frame(2.0);
        assert!(frame(50.0) <= Duration::from_secs(10));
        assert_eq!(reads.get(), 1);
        assert!(frame(60.0) <= Duration::from_secs(60));
        assert_eq!(reads.get(), 2);
    }

    /// The line under a friend says what the group does not: away or do not
    /// disturb, and the status text, also when offline.
    #[test]
    fn a_row_says_the_presence_and_the_status_text() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for (status, text, line) in [
            (
                Some("d"),
                Some("Bin im Urlaub"),
                "@jonas, Nicht stören, Bin im Urlaub",
            ),
            (Some("o"), None, "@jonas"),
            (Some("i"), Some("  "), "@jonas, Abwesend"),
            (None, Some("Im Zug"), "@jonas, Im Zug"),
            (Some("x"), None, "@jonas"),
        ] {
            assert_eq!(friend_line(&friend("Jonas", status, text)), line);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui::vec2;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;

    use crate::app::testkit::{
        FakeApi, Reply, account, click_role, launcher, lena, wait_for, wait_for_label,
        wait_for_path, wait_until_idle,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into};

    /// GEL-261: "Noch keine Freunde." comes with the way to one.
    #[test]
    fn an_empty_friend_list_offers_to_add_a_friend() {
        let _config = TempConfig::new("friends-empty");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                "friends": [], "incoming": [], "outgoing": []
            }))),
            ("GET", "/dms/requests") => Some(Reply::json(serde_json::json!([]))),
            _ => None,
        });
        let mut h = launcher(&api, "/d/friends");
        wait_until_idle(&mut h);
        h.get_by_label("Noch keine Freunde.");
        assert!(h.query_by_label(SEARCH).is_none(), "nobody to search");
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_label(&mut h, "Anfrage senden");
    }

    const JONAS: &str = "00000000-0000-4000-8000-0000000000f1";
    const MIA: &str = "00000000-0000-4000-8000-0000000000f2";
    const DM: &str = "00000000-0000-4000-8000-0000000000f3";

    /// Jonas, do not disturb with a status text, and Mia, offline with one;
    /// a DM with Jonas; the friend code K7QX-M2PD. Every request lands in
    /// `seen`.
    fn two_friends(seen: Arc<Mutex<Vec<String>>>) -> FakeApi {
        FakeApi::start(true, move |method, path, _| {
            seen.lock().push(format!("{method} {path}"));
            match (method, path) {
                ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                    "friends": [
                        {"user": {"id": JONAS, "name": "Jonas", "username": "jonas",
                                  "avatar_url": null},
                         "since": "2026-01-01T00:00:00Z", "status": "d",
                         "status_text": "Bin im Urlaub"},
                        {"user": {"id": MIA, "name": "Mia", "username": "mia",
                                  "avatar_url": null},
                         "since": "2026-01-01T00:00:00Z", "status_text": "Im Zug"}
                    ],
                    "incoming": [], "outgoing": []
                }))),
                ("GET", "/dms") => Some(Reply::json(serde_json::json!([{
                    "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
                    "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null}
                }]))),
                ("GET", "/me/friend-code") => {
                    Some(Reply::json(serde_json::json!({"code": "K7QX-M2PD"})))
                }
                ("GET", p) if p.starts_with("/channels/") && p.ends_with("/messages") => Some(
                    Reply::json(serde_json::json!({"messages": [], "has_more": false})),
                ),
                _ => None,
            }
        })
    }

    const JONAS_LINE: &str = "@jonas, Nicht stören, Bin im Urlaub";
    const MIA_LINE: &str = "@mia, Im Zug";
    const SEARCH: &str = "Freunde suchen";

    /// GEL-285: one list, who is online over who is not, with their status
    /// text.
    #[test]
    fn the_page_lists_who_is_online_first() {
        let _config = TempConfig::new("friends-online");
        let api = two_friends(Arc::default());
        let mut h = launcher(&api, "/d/friends");
        wait_for_label(&mut h, JONAS_LINE);
        wait_until_idle(&mut h);
        let title = |name: &str| h.get_by_role_and_label(Role::Heading, name).rect().top();
        let row = |line: &str| h.get_by_label(line).rect().top();
        let order = [
            title("Online"),
            row(JONAS_LINE),
            title("Offline"),
            row(MIA_LINE),
        ];
        assert!(order.is_sorted(), "{order:?}");
    }

    /// GEL-111: a friend's dot shows their presence by its shape: do not
    /// disturb with its bar, away as a crescent, offline as a ring.
    #[test]
    fn a_friends_dot_shows_their_presence() {
        use crate::app::testkit::drawn_dots;
        use crate::widgets::Presence;
        let _config = TempConfig::new("friends-dots");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                "friends": [
                    {"user": {"id": JONAS, "name": "Jonas", "username": "jonas",
                              "avatar_url": null},
                     "since": "2026-01-01T00:00:00Z", "status": "d"},
                    {"user": {"id": DM, "name": "Ada", "username": "ada", "avatar_url": null},
                     "since": "2026-01-01T00:00:00Z", "status": "i"},
                    {"user": {"id": MIA, "name": "Mia", "username": "mia", "avatar_url": null},
                     "since": "2026-01-01T00:00:00Z"}
                ],
                "incoming": [], "outgoing": []
            }))),
            _ => None,
        });
        let mut h = launcher(&api, "/d/friends");
        wait_for_label(&mut h, "@jonas, Nicht stören");
        wait_for_label(&mut h, "@mia");
        wait_until_idle(&mut h);
        let avatars = ["Profil von Jonas", "Profil von Ada", "Profil von Mia"];
        let dots = drawn_dots(&mut h, |h| {
            avatars
                .iter()
                .map(|label| h.get_by_role_and_label(Role::Button, label).rect())
                .collect()
        });
        assert_eq!(
            dots,
            [
                Some(Presence::Dnd),
                Some(Presence::Away),
                Some(Presence::Offline)
            ]
        );
    }

    /// GEL-111: a friend's status has its emoji in front of its text; an
    /// emoji alone is a status too.
    #[test]
    fn a_friends_status_shows_its_emoji() {
        let _config = TempConfig::new("friends-emoji");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                "friends": [
                    {"user": {"id": JONAS, "name": "Jonas", "username": "jonas",
                              "avatar_url": null},
                     "since": "2026-01-01T00:00:00Z", "status": "o",
                     "status_text": "Bin im Urlaub", "status_emoji": "🌴"},
                    {"user": {"id": MIA, "name": "Mia", "username": "mia", "avatar_url": null},
                     "since": "2026-01-01T00:00:00Z", "status": "i", "status_emoji": "🎧"}
                ],
                "incoming": [], "outgoing": []
            }))),
            _ => None,
        });
        let mut h = launcher(&api, "/d/friends");
        wait_for_label(&mut h, "@jonas, 🌴 Bin im Urlaub");
        wait_for_label(&mut h, "@mia, Abwesend, 🎧");
    }

    /// GEL-285: the search keeps who matches, says when nobody does, and
    /// is gone once the page was left (here for "Blockierte Personen").
    #[test]
    fn the_search_finds_friends_and_ends_with_the_visit() {
        let _config = TempConfig::new("friends-search");
        let api = two_friends(Arc::default());
        let mut h = launcher(&api, "/d/friends");
        wait_for_label(&mut h, JONAS_LINE);
        wait_for_label(&mut h, MIA_LINE);
        type_into(&mut h, SEARCH, "MI");
        wait_until_idle(&mut h);
        h.get_by_label(MIA_LINE);
        assert!(
            h.query_by_label(JONAS_LINE).is_none(),
            "Jonas does not match"
        );
        type_into(&mut h, SEARCH, "zz");
        wait_for_label(&mut h, "Niemand passt zu „MIzz“.");

        click_role(&mut h, Role::Button, "Weitere Aktionen");
        click_role(&mut h, Role::MenuItem, "Blockierte Personen");
        wait_for_path(&mut h, "/settings/privacy");
        wait_until_idle(&mut h);
        h.state_mut().app().expect("app").navigate("/d/friends");
        wait_for_label(&mut h, JONAS_LINE);
        wait_until_idle(&mut h);
        assert_eq!(
            input(&h, SEARCH).accesskit_node().value().as_deref(),
            Some("")
        );
        h.get_by_label(MIA_LINE);
    }

    /// GEL-285: a click on the avatar opens the profile, also of a friend
    /// without a DM; one on the row opens the DM.
    #[test]
    fn a_row_opens_the_dm_and_its_avatar_the_profile() {
        let _config = TempConfig::new("friends-row-click");
        let api = two_friends(Arc::default());
        let mut h = launcher(&api, "/d/friends");
        wait_for_label(&mut h, JONAS_LINE);
        click_role(&mut h, Role::Button, "Profil von Mia");
        // The dialog's title beside the avatar's button.
        wait_for(&mut h, "the profile", |h| {
            h.query_all_by_label("Profil von Mia").count() == 2
        });
        h.key_press(egui::Key::Escape);
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Jonas");
        wait_for_path(&mut h, &format!("/d/{DM}"));
    }

    static COPIED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn record(_: &egui::Context, text: &str) -> bool {
        COPIED.lock().push(text.to_owned());
        true
    }

    /// GEL-285: beside the own code its QR code and the link that fills it
    /// in, to copy.
    #[test]
    fn the_code_card_copies_its_link_and_shows_its_qr_code() {
        let _config = TempConfig::new("friends-code-link");
        let api = two_friends(Arc::default());
        let mut h = launcher(&api, "/d/friends");
        crate::screens::chat::clipboard::set_copier(&h.ctx.clone(), record);
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_label(&mut h, "K7QX-M2PD");
        h.get_by_role_and_label(Role::Image, "QR-Code zu deinem Freundescode");
        click_role(&mut h, Role::Button, "Link kopieren");
        wait_for_label(&mut h, "Kopiert");
        assert_eq!(
            *COPIED.lock(),
            [format!(
                "{}/friend/K7QX-M2PD",
                api.origin.trim_end_matches('/')
            )]
        );
    }

    /// GEL-285: a friend code's link opens "Freund hinzufügen" with the code in
    /// the field and sends nothing by itself.
    #[test]
    fn a_friend_link_fills_in_the_code() {
        let _config = TempConfig::new("friends-link");
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let api = two_friends(seen.clone());
        let mut h = launcher(&api, "/friend/K7QX-M2PD");
        wait_for_path(&mut h, "/d/friends");
        wait_for_label(&mut h, "Anfrage senden");
        wait_until_idle(&mut h);
        assert_eq!(
            input(&h, FIELD).accesskit_node().value().as_deref(),
            Some("K7QX-M2PD")
        );
        assert!(
            !seen.lock().iter().any(|r| r.starts_with("POST /friends")),
            "nothing sent"
        );
    }

    /// Signed out, the link waits for the sign-in.
    #[test]
    fn a_friend_link_signs_in_first() {
        let _config = TempConfig::new("friends-link-signed-out");
        let api = FakeApi::start(false, |_, _, _| None);
        let mut h = launcher(&api, "/friend/K7QX-M2PD");
        wait_for_path(&mut h, "/login");
        let redirect = h
            .state_mut()
            .app()
            .expect("app")
            .nav()
            .location()
            .redirect();
        assert_eq!(redirect.as_deref(), Some("/friend/K7QX-M2PD"));
    }

    type Page = egui_kittest::Harness<'static, crate::Launcher>;

    const FIELD: &str = "Benutzername oder Freundescode";

    /// "Freund hinzufügen" of `user` with `typed` in its field and sent; the
    /// API answers `POST /friends/requests` with `status` and `body`, and
    /// what was sent to it lands in the list.
    fn send(
        config: &str,
        user: serde_json::Value,
        typed: &str,
        status: u16,
        body: serde_json::Value,
    ) -> (TempConfig, Page, Arc<Mutex<Vec<serde_json::Value>>>) {
        let config = TempConfig::new(config);
        let sent: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, request| match (method, path) {
            ("POST", "/friends/requests") => {
                log.lock()
                    .push(serde_json::from_str(request).expect("json"));
                Some(Reply::status(status, body.clone()))
            }
            ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                "friends": [], "incoming": [], "outgoing": []
            }))),
            ("GET", "/dms/requests") => Some(Reply::json(serde_json::json!([]))),
            _ => account(&user, method, path),
        });
        let mut h = launcher(&api, "/d/friends");
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_label(&mut h, "Anfrage senden");
        type_into(&mut h, FIELD, typed);
        h.run_steps(2);
        click_role(&mut h, Role::Button, "Anfrage senden");
        (config, h, sent)
    }

    /// The field's description, as aria-describedby on the web.
    fn wait_for_error(h: &mut Page, text: &str) {
        wait_for(h, "the field's error", |h| {
            input(h, FIELD).accesskit_node().description().as_deref() == Some(text)
        });
    }

    /// GEL-269: a username and a friend code go in the one field.
    #[test]
    fn the_field_sends_a_username_or_a_code() {
        for (n, (user, typed, request)) in [
            (
                lena(),
                " @Jonas.B ",
                serde_json::json!({"username": "jonas.b"}),
            ),
            (
                lena(),
                "K7QX-M2PD",
                serde_json::json!({"code": "K7QX-M2PD"}),
            ),
            (
                lena(),
                "k7qx m2pd",
                serde_json::json!({"code": "k7qx m2pd"}),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let answer = serde_json::json!({"status": "outgoing"});
            let (_config, mut h, sent) =
                send(&format!("friends-sends-{n}"), user, typed, 200, answer);
            wait_for(&mut h, "the request", |_| !sent.lock().is_empty());
            assert_eq!(*sent.lock(), [request], "{typed:?}");
        }
    }

    /// GEL-269: what can be no username is said without asking the server,
    /// whose lookups are limited.
    #[test]
    fn an_invalid_username_is_said_without_a_request() {
        let answer = serde_json::json!({"status": "outgoing"});
        let (_config, mut h, sent) = send("friends-bad-name", lena(), "jo..nas", 200, answer);
        wait_for_error(&mut h, "Nur a–z, 0–9, _ und einzelne Punkte.");
        assert!(sent.lock().is_empty());
    }

    /// GEL-269: so is a username nobody has.
    #[test]
    fn an_unknown_username_is_said_at_the_field_alone() {
        let refusal = serde_json::json!({
            "error": "validation_failed",
            "message": "Some fields are invalid.",
            "fields": {"username": "unknown"}
        });
        let (_config, mut h, _) = send("friends-unknown-name", lena(), "jonas", 422, refusal);
        wait_for_error(
            &mut h,
            "Niemand hat diesen Benutzernamen oder Freundescode.",
        );
        wait_until_idle(&mut h);
        assert!(
            h.query_by_label_contains("Anfrage nicht gesendet")
                .is_none(),
            "no toast"
        );
    }

    /// GEL-265: an unknown code is said once, at the field: no toast.
    #[test]
    fn an_unknown_code_is_said_at_the_field_alone() {
        let refusal = serde_json::json!({
            "error": "validation_failed",
            "message": "Some fields are invalid.",
            "fields": {"code": "unknown"}
        });
        let (_config, mut h, _) = send("friends-unknown-code", lena(), "ZZZZ-ZZZZ", 422, refusal);
        wait_for_error(&mut h, "Diesen Freundescode gibt es nicht.");
        wait_until_idle(&mut h);
        assert!(
            h.query_by_label_contains("Anfrage nicht gesendet")
                .is_none(),
            "no toast"
        );
    }

    /// GEL-265: after a decline the toast says when to ask again.
    #[test]
    fn a_declined_request_says_when_to_ask_again() {
        let refusal = serde_json::json!({
            "error": "friend_request_declined",
            "message": "You can send a new friend request later.",
            "retry_after": 2400
        });
        let (_config, mut h, _) = send("friends-declined", lena(), "K7QX-M2PD", 409, refusal);
        wait_for_label(
            &mut h,
            "Anfrage nicht gesendet. Eine neue Freundschaftsanfrage geht in 40 Minuten wieder.",
        );
    }

    const REQUEST: &str = "00000000-0000-4000-8000-0000000000d2";

    /// Mara's request to Lena, as `GET /dms/requests` lists it: her first
    /// message at `at`, on four servers with Lena.
    fn request_from_mara(at: chrono::DateTime<chrono::Utc>) -> serde_json::Value {
        serde_json::json!({
            "id": REQUEST, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-00000000007d", "name": "Mara",
                     "avatar_url": null},
            "request": {"incoming": true, "remaining": 1},
            "first_message": {
                "id": "00000000-0000-4000-8000-000000000301",
                "author_id": "00000000-0000-4000-8000-00000000007d",
                "excerpt": "Hallo **Lena**, kennst du mich noch?",
                "kind": "text",
                "created_at": at.to_rfc3339(),
            },
            "shared_servers": [
                {"id": "00000000-0000-4000-8000-0000000005a1", "name": "Atelier"},
                {"id": "00000000-0000-4000-8000-0000000005a2", "name": "Club"},
            ],
            "shared_server_count": 4,
        })
    }

    /// The requests page with Mara's request; the API answers accepting it
    /// with `accept`.
    fn requests_page(config: &str, at: &str, accept: Reply) -> (TempConfig, Page) {
        requests_page_at(config, at, accept, chrono::Utc::now())
    }

    /// [`requests_page`] with Mara's first message written at `first`.
    fn requests_page_at(
        config: &str,
        at: &str,
        accept: Reply,
        first: chrono::DateTime<chrono::Utc>,
    ) -> (TempConfig, Page) {
        let config = TempConfig::new(config);
        let accept = Mutex::new(Some(accept));
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/dms/requests") => {
                Some(Reply::json(serde_json::json!([request_from_mara(first)])))
            }
            ("GET", p) if p == format!("/dms/{REQUEST}") => {
                Some(Reply::json(request_from_mara(first)))
            }
            ("GET", p) if p == format!("/channels/{REQUEST}/messages") => Some(Reply::json(
                serde_json::json!({"messages": [], "has_more": false}),
            )),
            ("POST", p) if p == format!("/dms/{REQUEST}/accept") => accept.lock().take(),
            ("POST", p) if p == format!("/dms/{REQUEST}/decline") => {
                Some(Reply::status(204, serde_json::Value::Null))
            }
            _ => crate::app::testkit::workspace(method, path),
        });
        let mut h = launcher(&api, at);
        wait_until_idle(&mut h);
        (config, h)
    }

    /// GEL-318: a request says what there is to decide on: the start of the
    /// first message, its time and the servers both are on.
    #[test]
    fn a_request_shows_its_first_message_time_and_shared_servers() {
        let at = chrono::Utc::now() - chrono::Duration::minutes(1);
        let (_config, mut h) = requests_page_at(
            "requests-row",
            "/d/friends",
            Reply::error(500, "internal"),
            at,
        );
        wait_for_label(&mut h, "Hallo Lena, kennst du mich noch?");
        let when = crate::screens::chat::time::format_list_time(at, chrono::Utc::now());
        let line = format!("{when}, über Atelier, Club und 2 weitere");
        h.get_by_label(&line);
        // The search finds Mara, whatever the accents (GEL-1043).
        type_into(&mut h, SEARCH, "márà");
        wait_until_idle(&mut h);
        h.get_by_label(&line);
    }

    /// GEL-318: when accepting failed, the list stays.
    #[test]
    fn a_failed_accept_stays_in_the_list() {
        let (_config, mut h) = requests_page(
            "requests-accept-fails",
            "/d/friends",
            Reply::error(500, "internal"),
        );
        click_role(&mut h, Role::Button, "Annehmen");
        wait_for(&mut h, "the failure's toast", |h| {
            h.query_by_label_contains("Das hat nicht geklappt.")
                .is_some()
        });
        // The error's toast stays on screen: the page does not go idle.
        h.run_steps(10);
        assert_eq!(
            h.state_mut().app().expect("app").nav().route().path(),
            "/d/friends"
        );
    }

    /// GEL-318: "Annehmen" in the list opens the conversation once the
    /// server took it.
    #[test]
    fn accepting_from_the_list_opens_the_conversation() {
        let mut accepted = request_from_mara(chrono::Utc::now());
        accepted.as_object_mut().expect("dm").remove("request");
        let (_config, mut h) =
            requests_page("requests-accept", "/d/friends", Reply::json(accepted));
        click_role(&mut h, Role::Button, "Annehmen");
        crate::app::testkit::wait_for_path(&mut h, &format!("/d/{REQUEST}"));
    }

    /// GEL-318: "Ablehnen" in the opened request goes back to the list and
    /// says it went through.
    #[test]
    fn declining_in_the_conversation_returns_to_the_list() {
        let (_config, mut h) = requests_page(
            "requests-decline",
            &format!("/d/{REQUEST}"),
            Reply::error(500, "internal"),
        );
        click_role(&mut h, Role::Button, "Ablehnen");
        crate::app::testkit::wait_for_path(&mut h, "/d/friends");
        wait_for_label(&mut h, "Anfrage abgelehnt.");
    }

    /// Declining waits for the notice with "Rückgängig" to go: undone, the
    /// request is back and the server never heard of it.
    #[test]
    fn an_undone_decline_keeps_the_request() {
        let _config = TempConfig::new("requests-undo");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/dms/requests") => Some(Reply::json(serde_json::json!([request_from_mara(
                chrono::Utc::now()
            )]))),
            _ => crate::app::testkit::workspace(method, path),
        });
        let mut h = launcher(&api, "/d/friends");
        click_role(&mut h, Role::Button, "Ablehnen");
        wait_for(&mut h, "the row to fold", |h| {
            h.query_by_role_and_label(Role::Button, "Ablehnen")
                .is_none()
        });
        click_role(&mut h, Role::Button, "Rückgängig");
        wait_for(&mut h, "the row", |h| {
            h.query_by_role_and_label(Role::Button, "Ablehnen")
                .is_some()
        });
        assert!(!api.asked_starting("POST /api/dms/"));
    }

    /// Someone who asks for both is let in with one answer.
    #[test]
    fn accepting_a_message_takes_the_friend_request_too() {
        let _config = TempConfig::new("requests-both");
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = seen.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if method != "GET" {
                log.lock().push(format!("{method} {path}"));
            }
            match (method, path) {
                ("GET", "/dms/requests") => {
                    Some(Reply::json(serde_json::json!([request_from_mara(
                        chrono::Utc::now()
                    )])))
                }
                ("GET", "/friends") => Some(Reply::json(serde_json::json!({
                    "friends": [], "outgoing": [],
                    "incoming": [{
                        "user": {"id": "00000000-0000-4000-8000-00000000007d", "name": "Mara",
                                 "username": "mara", "avatar_url": null},
                        "created_at": "2026-01-01T00:00:00Z",
                    }],
                }))),
                _ => crate::app::testkit::workspace(method, path),
            }
        });
        let mut h = launcher(&api, "/d/friends");
        wait_for(&mut h, "both requests", |h| {
            h.query_all_by_role_and_label(Role::Button, "Annehmen")
                .count()
                == 2
        });
        crate::app::testkit::click_last(&mut h, Role::Button, "Annehmen");
        wait_for(&mut h, "both answers", |_| seen.lock().len() == 2);
        let mut seen = seen.lock().clone();
        seen.sort();
        assert_eq!(seen[0], format!("POST /dms/{REQUEST}/accept"));
        assert!(seen[1].starts_with("POST /friends/"), "{seen:?}");
    }

    /// In the smallest window every button of a row is inside it.
    #[test]
    fn a_narrow_page_keeps_every_button() {
        let _config = TempConfig::new("friends-narrow");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/dms/requests") => Some(Reply::json(serde_json::json!([request_from_mara(
                chrono::Utc::now()
            )]))),
            _ => crate::app::testkit::workspace(method, path),
        });
        let mut h = launcher(&api, "/d/friends");
        h.set_size(vec2(480.0, 360.0));
        wait_for_label(&mut h, "Hallo Lena, kennst du mich noch?");
        wait_until_idle(&mut h);
        let page = h.ctx.content_rect();
        for name in [
            "Ablehnen",
            "Annehmen",
            "Freund hinzufügen",
            "Weitere Aktionen",
        ] {
            let at = h.get_by_role_and_label(Role::Button, name).rect();
            assert!(page.contains_rect(at), "{name}: {at:?}");
        }
        click_role(&mut h, Role::Button, "Ablehnen");
        wait_for_label(&mut h, "Anfrage abgelehnt.");
    }
}
