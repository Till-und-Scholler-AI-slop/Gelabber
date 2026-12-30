//! Who someone is, at the place where they were clicked: their picture and
//! name, what they do right now with the way there, and one row of actions
//! ([`bar`], also in the whole profile beside the page).

use egui::{Rect, Sense, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::store::PersonCall;
use gelabber_client::{Permission, Role};
use gelabber_i18n::{common as words, members, voice as voice_texts};
use uuid::Uuid;

use super::profile::Facts;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::name::Name;
use crate::route::Route;
use crate::screens::layout::{self, Right};
use crate::screens::server_settings::roles::{self, Roles};
use crate::screens::server_settings::transfer;
use crate::screens::settings::card::safe_color;
use crate::screens::shell::person_menu::{self, Act, Entry as Listed, Person, Surface};
use crate::screens::shell::{common, friends, member_messages};
use crate::screens::voice::entry::{self, Entry};
use crate::screens::voice::{hint, live_preview, mixer};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{
    self, Avatar, AvatarFrame, Button, IconButton, Popover, float, framed, menu, opener, popover,
};

const WIDTH: f32 = 280.0;
const PAD: f32 = 12.0;
const FACE: f32 = 48.0;

/// Someone, and the server they were met in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Who {
    pub user: Uuid,
    pub server: Option<Uuid>,
}

pub struct PersonCard {
    who: Who,
    /// What was clicked.
    from: Rect,
    requested: bool,
    bar: Bar,
}

impl PersonCard {
    pub fn new(ctx: &egui::Context, user: Uuid, server: Option<Uuid>) -> Self {
        Self {
            who: Who { user, server },
            from: opener::place(ctx),
            requested: false,
            bar: Bar::default(),
        }
    }
}

/// Draws the card; `false` once it is closed.
pub fn show(ui: &mut Ui, app: &mut AppCtx, card: &mut PersonCard) -> bool {
    let ctx = ui.ctx().clone();
    let who = card.who;
    if !card.requested {
        card.requested = true;
        // One's own too: the session has neither what one shows here nor
        // whether an operator's badge shows.
        app.client.load_profile(who.user, who.server);
    }
    if who.server.is_none() {
        app.client.load_calls(Some(who.user));
    }
    if card.bar.hands_over(&ctx, app, who) {
        return true;
    }
    let Some(facts) = Facts::of(app, who, &card.bar.roles) else {
        // Kept while the profile of someone unknown loads.
        return super::profile::loading(app, who);
    };
    let from = card.from;
    let popover = Popover::new(("person-card", who.user), from)
        .min_width(WIDTH)
        .max_width(WIDTH)
        .padding(PAD);
    // In a header the card hangs under it, elsewhere it stands beside what
    // was clicked.
    let popover = if from.bottom() <= layout::HEADER_HEIGHT {
        popover
    } else {
        popover.beside(from)
    };
    let done = popover.show(&ctx, |ui| {
        ui.set_width(WIDTH - 2.0 * (PAD + 1.0));
        ui.spacing_mut().item_spacing.y = space::S3;
        opener::dialog_shown(ui.ctx(), ui.layer_id());
        rim(ui, facts.person.accent_color.as_deref());
        head(ui, app, &facts);
        let went = doing(ui, app, who, &facts);
        if facts.volume {
            mixer::person(ui, app.call, who.user, &facts.person.name, None);
        }
        bar(ui, app, &mut card.bar, who, &facts, Place::Card) || went
    });
    done == Some(false)
}

/// The person's own colour, as the card's edge.
fn rim(ui: &Ui, accent: Option<&str>) {
    let Some(color) = safe_color(accent) else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    let panel = float::panel(ui.ctx());
    let painter = ui.painter().with_clip_rect(panel.expand(1.0));
    let line = widgets::line(ui.ctx(), color.gamma_multiply(0.7));
    painter.rect_stroke(panel, corner(theme.radius.lg), line, StrokeKind::Inside);
}

fn head(ui: &mut Ui, app: &AppCtx, facts: &Facts) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let person = &facts.person;
    let left = FACE + space::S3;
    let room = ui.available_width() - left;
    let name = person.nickname.as_deref().unwrap_or(&person.name);
    let title = Name::new(ui, &person.name_style, text::TITLE_SM);
    let title = title.line(ui, name, c.text, room);
    let mut lines = Vec::new();
    if let Some(username) = &person.username {
        lines.push(format!("@{username}"));
    }
    if person.deactivated {
        lines.push(members::deactivated().to_owned());
    } else if let Some(status) = &person.status {
        lines.push(status.clone());
    }
    let lines: Vec<Block> = lines
        .iter()
        .map(|line| common::line(ui, line, text::META, c.muted, room))
        .collect();
    let height = title.height() + lines.iter().map(Block::height).sum::<f32>();
    let size = vec2(ui.available_width(), height.max(FACE));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let face = Rect::from_min_size(rect.min, Vec2::splat(FACE));
    let frame = AvatarFrame::of(
        person.avatar_decoration.as_deref(),
        person.accent_color.as_deref(),
    );
    framed(ui, face, frame, c.elevated, || {
        Avatar::new(person.id, &person.name)
            .image(person.avatar_url.as_deref(), app.images)
            .presence((!person.deactivated && !person.bot).then_some(facts.presence))
            .ring(c.elevated)
            .open(true)
            .paint(ui, face);
    });
    let mut at = pos2(rect.left() + left, rect.center().y - height / 2.0);
    let heading = ui.interact(rect, ui.scope_id().with("who"), Sense::hover());
    let said = if facts.own {
        members::profile_own().to_owned()
    } else {
        members::profile_title(name)
    };
    widgets::announce(&heading, egui::Role::Heading, &said);
    title.paint(ui.painter(), at);
    at.y += title.height();
    for line in &lines {
        line.paint(ui.painter(), at);
        let read = ui.interact(
            Rect::from_min_size(at, line.size()),
            ui.scope_id().with(("line", at.y as i32)),
            Sense::hover(),
        );
        widgets::announce(&read, egui::Role::Label, line.galley.text());
        at.y += line.height();
    }
}

/// What the person does right now: "In Sofa mit Mira" and the way there, or
/// their Live with its picture. Whether it was taken.
pub fn doing(ui: &mut Ui, app: &mut AppCtx, who: Who, facts: &Facts) -> bool {
    let Some(place) = &facts.place else {
        return false;
    };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (server, channel) = (place.server, place.channel);
    let offer = if place.live {
        hint::watch_offer(app, server, channel, who.user).map(|word| (Entry::Watch, word))
    } else {
        Some(entry::entry(app, server, channel, &[]))
            .filter(|(way, _)| !facts.own && *way == Entry::Join)
            .map(|(way, _)| (way, voice_texts::come_along()))
    };
    let mut pressed = None;
    let width = ui.available_width();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        if place.live
            && let Some(picture) =
                live_preview::texture(ui.ctx(), app.client, (server, channel, who.user))
        {
            let size = vec2(width, (width * 9.0 / 16.0).round());
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            crate::images::paint_cover(ui.painter(), rect, corner(theme.radius.sm), &picture);
        }
        let button = offer.map(|(way, word)| (way, Button::new(word).small()));
        let button_width = button
            .as_ref()
            .map_or(0.0, |(_, button)| button.natural_width(ui) + space::S2);
        let room = width - button_width;
        let title = common::line(
            ui,
            &place_text(place),
            text::BODY.weight(500.0),
            c.text,
            room,
        );
        let beneath = facts
            .elsewhere(who)
            .map(str::to_owned)
            .or_else(|| facts.company_text())
            .map(|line| common::line(ui, &line, text::META, c.muted, room));
        let height = title.height() + beneath.as_ref().map_or(0.0, Block::height);
        let size = vec2(width, height.max(control::SM));
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let words = title
            .width()
            .max(beneath.as_ref().map_or(0.0, Block::width));
        let at = pos2(row.left(), row.center().y - height / 2.0);
        let link = Rect::from_min_size(at, vec2(words, height));
        let response = ui.interact(link, ui.scope_id().with("place"), Sense::click());
        widgets::announce(&response, egui::Role::Link, &place_text(place));
        if let Some(beneath) = &beneath {
            let below = pos2(at.x, at.y + title.height());
            beneath.paint(ui.painter(), below);
            let read = ui.interact(
                Rect::from_min_size(below, beneath.size()),
                ui.scope_id().with("company"),
                Sense::hover(),
            );
            widgets::announce(&read, egui::Role::Label, beneath.galley.text());
        }
        title.paint(ui.painter(), at);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let y = at.y + title.height() - 2.0;
            let line = widgets::line(ui.ctx(), c.muted);
            ui.painter().hline(at.x..=at.x + title.width(), y, line);
        }
        if response.has_focus() && widgets::keyboard_focus(ui.ctx()) {
            widgets::focus_ring(ui.painter(), link, theme.radius.xs, &theme);
        }
        if response.clicked() {
            pressed = Some(Entry::Open);
        }
        if let Some((way, button)) = button {
            let size = vec2(button_width - space::S2, control::SM);
            let min = pos2(row.right() - size.x, row.center().y - size.y / 2.0);
            if ui.put(Rect::from_min_size(min, size), button).clicked() {
                pressed = Some(way);
            }
        }
    });
    if let Some(way) = pressed {
        entry::enter(ui.ctx(), app, way, server, channel, &[who.user]);
    }
    pressed.is_some()
}

/// "In Sofa" or "Live in Sofa".
fn place_text(place: &PersonCall) -> String {
    if place.live {
        members::profile_live_in(&place.channel_name)
    } else {
        members::profile_in_room(&place.channel_name)
    }
}

/// Where the row of actions stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Card,
    Whole,
}

/// What the row of actions keeps while it is shown.
#[derive(Default)]
pub struct Bar {
    /// The role picker's writes, shown ahead of the server's answers; its
    /// own, so the settings page's state is left alone.
    pub(super) roles: Box<Roles>,
    /// "Server übergeben" to the person (GEL-134).
    transfer: Option<transfer::Dialog>,
}

impl Bar {
    /// Draws the dialog that has the place of the person, if one has.
    pub fn hands_over(&mut self, ctx: &egui::Context, app: &mut AppCtx, who: Who) -> bool {
        let Some(dialog) = &mut self.transfer else {
            return false;
        };
        let detail = who
            .server
            .and_then(|server| app.client.with_state(|s| s.detail(server).cloned()));
        let open = detail.is_some_and(|detail| dialog.show(ctx, app, &detail));
        if !open {
            self.transfer = None;
        }
        open
    }
}

/// An entry of "Mehr".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum More {
    Whole,
    Act(Act),
    Messages,
    Roles,
    Transfer,
    Line,
}

/// "Nachricht", or what comes first for this person, a call and "Mehr".
/// Whether the person was left for something else.
pub fn bar(
    ui: &mut Ui,
    app: &mut AppCtx,
    state: &mut Bar,
    who: Who,
    facts: &Facts,
    at: Place,
) -> bool {
    let ctx = ui.ctx().clone();
    let detail = who
        .server
        .and_then(|server| app.client.with_state(|s| s.detail(server).cloned()));
    if let Some(detail) = &detail {
        roles::poll(ui, app, &mut state.roles, detail);
    }
    let member = detail
        .as_ref()
        .and_then(|d| d.members.iter().find(|m| m.user_id == who.user));
    let surface = if member.is_some() {
        Surface::MemberList
    } else {
        Surface::Dm
    };
    let person = Person::new(who.user, facts.person.name.as_str(), surface).in_server(who.server);
    let context = person_menu::context(&ctx, app, &person);
    let acts: Vec<Listed> = person_menu::person_menu_entries(&context)
        .into_iter()
        .filter(|entry| match entry {
            Listed::Act(Act::Profile | Act::Message) => false,
            // Not where the server would refuse it (GEL-320).
            Listed::Act(Act::AddFriend) => facts.can_friend,
            _ => true,
        })
        .collect();
    let first = |wanted: &[Act]| {
        acts.iter().find_map(|entry| match entry {
            Listed::Act(act) if wanted.contains(act) => Some(*act),
            _ => None,
        })
    };
    let writes = !context.own && !context.bot && !context.blocked && facts.can_message;
    let main = if context.own || writes {
        None
    } else {
        first(&[Act::Unblock, Act::Accept, Act::AddFriend])
    };

    let search_in = detail
        .as_ref()
        .filter(|_| member.is_some())
        .and_then(|detail| member_messages::channel(&ctx, app, detail));
    let edits = member.is_some_and(|m| m.role != Role::Owner)
        && detail
            .as_ref()
            .is_some_and(|d| d.server.can(Permission::ManageServer));
    let transfers = member
        .zip(detail.as_ref())
        .is_some_and(|(m, d)| d.server.role == Role::Owner && transfer::can_receive(d, m));
    // In the conversation with them, "Nachricht" leads nowhere.
    let dm = app.client.with_state(|s| s.dm_with(who.user).map(|d| d.id));
    let here = matches!(*app.nav.route(), Route::Dm(c) if Some(c) == dm);
    let whole = writes && here && at == Place::Card;
    let mut entries = more(&acts, main, at, (search_in.is_some(), edits, transfers));

    if whole {
        entries.retain(|entry| *entry != More::Whole);
    }
    let calls = writes && friends::may_call(app, who.user);
    let squares = usize::from(calls) + usize::from(!entries.is_empty());
    let high = match at {
        Place::Card => control::FLOAT,
        Place::Whole => control::MD,
    };
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, high), Sense::hover());
    let step = high + space::S1;
    let rest = width - squares as f32 * step;
    let mut left = false;
    let wide = Rect::from_min_size(row.min, vec2(rest, high));
    let write = gelabber_i18n::friends::action_message();
    let label = if context.own {
        Some(members::profile_edit())
    } else if whole {
        Some(members::profile_whole())
    } else if writes && !here {
        Some(write)
    } else {
        main.map(Act::label)
    };
    if let Some(label) = label {
        let button = Button::new(label).width(rest).height(high);
        // Lifting a block is no invitation.
        let button = if main == Some(Act::Unblock) {
            button
        } else {
            button.primary()
        };
        let pressed = ui.put(wide, button);
        popover::autofocus(&pressed);
        if pressed.clicked() {
            left = true;
            if context.own {
                app.nav.navigate("/settings/profile");
            } else if whole {
                show_whole(&ctx, who);
            } else if writes {
                friends::message(app, who.user);
            } else if let Some(act) = main {
                person_menu::run(&ctx, app, &person, act);
                left = false;
            }
        }
    }
    let square = |n: usize| {
        let x = row.right() - (squares - n) as f32 * step + space::S1;
        Rect::from_min_size(pos2(x, row.top()), Vec2::splat(high))
    };
    if calls {
        let call = IconButton::new(Icon::Phone, voice_texts::call_start())
            .at(square(0))
            .icon_size(18.0)
            .id(ui.scope_id().with("call"));
        if ui.add(call).clicked() {
            friends::start_call(&ctx, app, who.user);
            left = true;
        }
    }
    if entries.is_empty() {
        return left;
    }
    let corner_at = square(squares - 1);
    let button = IconButton::new(Icon::More, words::more())
        .at(corner_at)
        .icon_size(18.0)
        .id(ui.scope_id().with("more"));
    let trigger = ui.add(button);
    let search = members::profile_messages(&facts.person.name);
    let picked = menu::menu(ui, &trigger, |ui| {
        let mut picked = None;
        for (n, entry) in entries.iter().enumerate() {
            let (icon, label, danger) = match entry {
                More::Whole => (Icon::User, members::profile_whole(), false),
                More::Act(act) => (act.icon(), act.label(), act.danger()),
                More::Messages => (Icon::Search, search.as_str(), false),
                More::Roles => (Icon::Users, members::profile_edit_roles(), false),
                More::Transfer => (Icon::ArrowRight, members::moderation_transfer(), false),
                More::Line => {
                    float::rule(ui);
                    continue;
                }
            };
            let response = ui
                .push_id(n, |ui| menu::toned_entry(ui, Some(icon), label, danger))
                .inner;
            if response.clicked() {
                picked = Some(*entry);
            }
        }
        picked
    });
    match picked {
        Some(More::Whole) => {
            show_whole(&ctx, who);
            left = true;
        }
        Some(More::Act(act)) => {
            opener::opened_from(&ctx, trigger.id);
            person_menu::run(&ctx, app, &person, act);
        }
        Some(More::Messages) => {
            if let (Some(server), Some(channel), Some(member)) = (who.server, search_in, member) {
                member_messages::open(&ctx, app, server, channel, member);
                left = true;
            }
        }
        Some(More::Roles) => state
            .roles
            .toggle_picker(roles::PickerAt::Profile, who.user),
        Some(More::Transfer) => state.transfer = Some(transfer::Dialog::to(who.user)),
        Some(More::Line) | None => {}
    }
    if let (Some(detail), Some(member)) = (&detail, member) {
        let of = (roles::PickerAt::Profile, member);
        let picked = roles::picker_popover(ui, app, &mut state.roles, detail, of, corner_at);
        if let roles::Picked::Manage = picked {
            let server = detail.server.id;
            app.nav
                .navigate(&format!("/s/{server}/settings#server-settings-rollen"));
            left = true;
        }
    }
    left
}

/// Shows the whole profile beside the page.
pub(crate) fn show_whole(ctx: &egui::Context, who: Who) {
    let (server, user) = (who.server, who.user);
    // It stands beside the page, which the stage in full screen covers.
    crate::screens::voice::fullscreen::leave(ctx);
    layout::ask(ctx, Some(Right::Person { server, user }));
}

/// The entries of "Mehr" in the member menu's order; `main` has the row's
/// button. `offers`: their messages, their roles, the server itself.
fn more(
    acts: &[Listed],
    main: Option<Act>,
    at: Place,
    (messages, edits, transfers): (bool, bool, bool),
) -> Vec<More> {
    let mut out = Vec::new();
    if at == Place::Card {
        out.push(More::Whole);
    }
    let mut own = vec![(messages, More::Messages), (edits, More::Roles)];
    for entry in acts {
        // Before what is done against someone, what is only about them.
        let turns = matches!(
            entry,
            Listed::Separator | Listed::Act(Act::Block | Act::Unblock | Act::Report)
        );
        if turns {
            out.extend(own.drain(..).filter(|(on, _)| *on).map(|(_, entry)| entry));
        }
        match entry {
            Listed::Separator => out.push(More::Line),
            Listed::Act(act) if Some(*act) == main => {}
            Listed::Act(act) => {
                if transfers && *act == Act::Kick {
                    out.push(More::Transfer);
                }
                out.push(More::Act(*act));
            }
        }
    }
    out.extend(own.drain(..).filter(|(on, _)| *on).map(|(_, entry)| entry));
    if transfers && !out.contains(&More::Transfer) {
        out.push(More::Transfer);
    }
    out
}

#[cfg(test)]
pub(crate) mod testing {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use crate::app::testkit::{click_role, wait_until, wait_until_idle};

    type Harness<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;

    /// The names in the open "Mehr" of the person shown last.
    pub fn entries(h: &Harness<'_>) -> Vec<String> {
        use egui_kittest::kittest::NodeT as _;
        h.query_all_by_role(Role::MenuItem)
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    }

    /// Opens "Mehr" of the person shown last: the card's, else the whole
    /// profile's.
    pub fn more(h: &mut Harness<'_>) {
        wait_until_idle(h);
        wait_until(h, "the person's menu", |h| {
            if !entries(h).is_empty() {
                return true;
            }
            let more = h
                .query_all_by_role_and_label(Role::Button, "Mehr")
                .last()
                .map(|n| n.rect().center());
            if let Some(at) = more {
                crate::app::testkit::press_at(h, at);
                h.run_steps(2);
            }
            false
        });
        wait_until_idle(h);
    }

    /// Chooses `entry` of "Mehr".
    pub fn choose(h: &mut Harness<'_>, entry: &str) {
        more(h);
        click_role(h, Role::MenuItem, entry);
        wait_until(h, "the menu to close", |h| entries(h).is_empty());
    }

    /// From the card to the whole profile beside the page.
    pub fn whole(h: &mut Harness<'_>) {
        choose(h, "Ganzes Profil");
        wait_until(h, "the whole profile", |h| {
            h.query_by_role_and_label(Role::Heading, "Profil").is_some()
        });
        wait_until_idle(h);
    }
}
