//! What a profile lists as shared (components/ProfileShared.tsx, GEL-102):
//! "Gemeinsame Server" and "Gemeinsame Freunde", the first entries by name
//! with their pictures and the number of the rest. The server leaves out
//! what the viewer may not see.

use egui::{Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2};
use gelabber_client::{FriendPerson, MutualServer, NameStyle, PublicProfile, SharedList};
use gelabber_i18n::members;
use uuid::Uuid;

use crate::images::Images;
use crate::initials::{tile_initials, tile_tone};
use crate::name::Name;
use crate::screens::shell::common;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::eased;

const NOTE: TextStyle = TextStyle::new(13.0, 400.0, 1.5);
/// `.profile-shared__entry`: a 28px picture, padding 5, a 1px border.
const HEIGHT: f32 = 40.0;
const PICTURE: f32 = 28.0;
/// Left of the name: border, padding, picture and gap.
const NAME_X: f32 = 1.0 + 5.0 + PICTURE + 8.0;
const NAME_RIGHT: f32 = 11.0 + 1.0;

/// The two lists of someone's profile, friends by the viewer's nicknames.
#[derive(Default)]
pub struct Shared {
    servers: Option<SharedList<MutualServer>>,
    friends: Option<SharedList<(FriendPerson, String)>>,
}

/// An entry that was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Server(Uuid),
    Friend(Uuid),
}

impl Shared {
    pub fn of(s: &gelabber_client::State, profile: &PublicProfile) -> Self {
        let named = |person: &FriendPerson| {
            let name = s.nickname(person.id).unwrap_or(&person.name).to_owned();
            (person.clone(), name)
        };
        Self {
            servers: profile.mutual_servers.clone(),
            friends: profile.mutual_friends.as_ref().map(|list| SharedList {
                items: list.items.iter().map(named).collect(),
                more: list.more,
            }),
        }
    }

    /// The sections with an entry, and what was pressed in them.
    pub fn show(&self, ui: &mut Ui, images: &Images) -> Option<Picked> {
        let mut picked = None;
        section(
            ui,
            members::profile_mutual_servers(),
            &self.servers,
            |ui, server| {
                if server_entry(ui, images, server) {
                    picked = Some(Picked::Server(server.id));
                }
            },
        );
        section(
            ui,
            members::profile_mutual_friends(),
            &self.friends,
            |ui, (person, name)| {
                if friend_entry(ui, images, person, name) {
                    picked = Some(Picked::Friend(person.id));
                }
            },
        );
        picked
    }
}

/// `.profile-shared`: the heading, the entries in rows, "und 3 weitere".
/// Nothing for an empty list, or without one.
fn section<T>(
    ui: &mut Ui,
    title: &str,
    list: &Option<SharedList<T>>,
    mut entry: impl FnMut(&mut Ui, &T),
) {
    let Some(list) = list.as_ref().filter(|list| !list.items.is_empty()) else {
        return;
    };
    let muted = Theme::of(ui.ctx()).c.muted;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let heading = text::label(ui, title, NOTE, muted);
        crate::widgets::announce(&heading, Role::Heading, title);
        super::row(ui, HEIGHT, 8.0, |ui| {
            for item in &list.items {
                entry(ui, item);
            }
        });
        if list.more > 0 {
            let more = members::profile_mutual_more(list.more);
            let shown = text::label(ui, &more, NOTE, muted);
            crate::widgets::announce(&shown, Role::Label, &more);
        }
    });
}

fn server_entry(ui: &mut Ui, images: &Images, server: &MutualServer) -> bool {
    let theme = Theme::of(ui.ctx());
    let room = ui.max_rect().width() - NAME_X - NAME_RIGHT;
    let name = common::line(ui, &server.name, text::BODY, theme.c.text, room);
    let id = ("mutual-server", server.id);
    let (picture, clicked) = entry(ui, id, Role::Link, &server.name, &name);
    common::server_icon(
        ui,
        images,
        picture,
        server.icon_url.as_deref(),
        &tile_initials(&server.name),
        theme.tile(tile_tone(&server.id.to_string())),
        11.0,
    );
    clicked
}

fn friend_entry(ui: &mut Ui, images: &Images, person: &FriendPerson, shown: &str) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let room = ui.max_rect().width() - NAME_X - NAME_RIGHT;
    let name = Name::new(ui, &NameStyle::personal(person.style), text::BODY);
    let name = name.line(ui, shown, c.text, room);
    let id = ("mutual-friend", person.id);
    let (picture, clicked) = entry(ui, id, Role::Button, shown, &name);
    let url = person.avatar_url.as_deref();
    common::avatar(
        ui,
        images,
        picture,
        Some(person.id),
        &person.name,
        url,
        11.0,
        1.0,
        c.panel,
    );
    clicked
}

/// The bordered face with its name; where its picture goes, and whether it
/// was pressed.
fn entry(ui: &mut Ui, id: (&str, Uuid), role: Role, label: &str, name: &Block) -> (Rect, bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let size = Vec2::new(NAME_X + name.width() + NAME_RIGHT, HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(role, true, label));
    let rect = crate::widgets::snap(ui.ctx(), rect);
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        egui::Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter().rect(
        rect,
        corner(9.0),
        fill,
        egui::Stroke::new(1.0, c.border),
        egui::StrokeKind::Inside,
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 9.0, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    common::paint_mid(ui.painter(), name, rect.left() + NAME_X, rect.center().y);
    let picture = Rect::from_min_size(
        pos2(rect.left() + 6.0, rect.center().y - PICTURE / 2.0),
        Vec2::splat(PICTURE),
    );
    (picture, response.clicked())
}
