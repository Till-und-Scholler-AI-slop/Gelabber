//! The folders of servers on the rail (GEL-192; the web's `railRows` and
//! components/RailFolder.tsx): the rows the rail shows, a folder's tile,
//! and the panel behind an open folder's servers.

use egui::{Id, Rect, Response, Ui, Vec2, pos2};
use gelabber_client::{Badge, RailFolder, RailItem, RailLayout};
use gelabber_i18n::{intl, shell};
use uuid::Uuid;

use super::{ROW, Server};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::initials::tile_initials;
use crate::screens::shell::common;
use crate::screens::shell::row_menu::{self, Owner};
use crate::text::TextStyle;
use crate::theme::{Theme, corner, mix, role_color};
use crate::widgets::count_badge;
use crate::widgets::tooltip::{Side, Tooltip};

/// `.server-folder-face`, 2px apart.
const FACE: f32 = 17.0;
const FACE_GAP: f32 = 2.0;

/// A row of the rail.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    /// A server's tile.
    Server {
        id: Uuid,
        /// The open folder it stands in.
        folder: Option<Uuid>,
    },
    /// A folder's, whose servers have rows of their own while it is open.
    Folder {
        look: RailFolder,
        servers: Vec<Uuid>,
        open: bool,
    },
}

impl Row {
    /// The server's or the folder's.
    pub fn id(&self) -> Uuid {
        match self {
            Self::Server { id, .. } => *id,
            Self::Folder { look, .. } => look.id,
        }
    }

    /// The tile's, which holds the focus.
    pub fn item(&self) -> Id {
        match self {
            Self::Server { id, .. } => server_item(*id),
            Self::Folder { look, .. } => folder_item(look.id),
        }
    }

    /// Whether `server`'s tile is this one: its own, or the closed folder's
    /// it is in.
    pub fn stands_for(&self, server: Uuid) -> bool {
        match self {
            Self::Server { id, .. } => *id == server,
            Self::Folder { open, servers, .. } => !open && servers.contains(&server),
        }
    }
}

pub(in crate::screens::shell) fn server_item(id: Uuid) -> Id {
    Id::unique(("rail-server", id))
}

pub(in crate::screens::shell) fn folder_item(id: Uuid) -> Id {
    Id::unique(("rail-folder", id))
}

pub(super) fn rows(layout: RailLayout, closed: &[Uuid]) -> Vec<Row> {
    let mut rows = Vec::new();
    for item in layout.0 {
        match item {
            RailItem::Server(id) => rows.push(Row::Server { id, folder: None }),
            RailItem::Folder(look, servers) => {
                let open = !closed.contains(&look.id);
                let folder = Some(look.id);
                let inside: Vec<Row> = servers
                    .iter()
                    .filter(|_| open)
                    .map(|id| Row::Server { id: *id, folder })
                    .collect();
                rows.push(Row::Folder {
                    look,
                    servers,
                    open,
                });
                rows.extend(inside);
            }
        }
    }
    rows
}

/// What the folder is called: its name, or those of its servers, "Spiele,
/// Familie und 2 weitere".
pub(in crate::screens::shell) fn label(look: &RailFolder, names: &[&str]) -> String {
    match look.name.as_deref() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ if names.len() <= 3 => intl::and_list(names),
        _ => shell::rail_folder_unnamed(&names[..2].join(", "), names.len() - 2),
    }
}

/// The panel behind the open folder's tile and those of its `servers`,
/// from the row's upper edge on.
pub(super) fn panel(ui: &Ui, theme: &Theme, look: &RailFolder, servers: usize, row: Rect) {
    let c = theme.c;
    let rect = Rect::from_min_max(
        pos2(row.left() + 6.0, row.top() + 4.0),
        // Up to the rail's border.
        pos2(
            row.right() - 1.0 - 6.0,
            row.top() + ROW * (servers + 1) as f32 - 4.0,
        ),
    );
    let color = look.role_color().and_then(role_color).unwrap_or(c.muted);
    ui.painter().rect_filled(
        rect,
        corner(theme.radius.lg + 4.0),
        mix(c.rail, color, 0.16),
    );
}

/// A folder with its servers, top to bottom.
pub(super) struct Folder<'a> {
    pub look: &'a RailFolder,
    pub servers: Vec<&'a Server>,
    pub open: bool,
}

impl<'a> Folder<'a> {
    /// The folder of `row`, if it is one, with those of `servers` in it.
    pub fn of(row: &'a Row, servers: &'a [Server]) -> Option<Self> {
        let Row::Folder {
            look,
            servers: inside,
            open,
        } = row
        else {
            return None;
        };
        Some(Self {
            look,
            servers: inside
                .iter()
                .filter_map(|id| servers.iter().find(|server| server.id == *id))
                .collect(),
            open: *open,
        })
    }

    pub fn label(&self) -> String {
        let names: Vec<&str> = self.servers.iter().map(|s| s.name.as_str()).collect();
        label(self.look, &names)
    }

    /// What its tile counts: open, its servers' own tiles say it.
    pub fn badge(&self) -> Badge {
        self.servers
            .iter()
            .filter(|_| !self.open)
            .fold(Badge::default(), |sum, server| sum + server.badge)
    }

    /// Its tile's picture: closed, up to four of its servers' on its
    /// colour; open, a folder in it.
    pub fn face(&self, ui: &Ui, app: &AppCtx, theme: &Theme, tile: Rect) {
        let c = theme.c;
        let color = self.look.role_color().and_then(role_color);
        if self.open {
            let ink = mix(c.text, color.unwrap_or(c.muted), 0.7);
            icons::paint_centered(ui.painter(), Icon::Folder, tile, 22.0, ink);
            return;
        }
        let ground = color.unwrap_or_else(|| mix(c.surface, c.muted, 0.5));
        ui.painter()
            .rect_filled(tile, corner(theme.radius.lg), mix(c.surface, ground, 0.3));
        let grid = 2.0 * FACE + FACE_GAP;
        let corner = tile.center() - Vec2::splat(grid / 2.0);
        for (i, server) in self.servers.iter().take(4).enumerate() {
            let at = Vec2::new((i % 2) as f32, (i / 2) as f32) * (FACE + FACE_GAP);
            let initial: String = tile_initials(&server.name).chars().take(1).collect();
            super::server_face(
                ui,
                app,
                theme,
                Rect::from_min_size(corner + at, Vec2::splat(FACE)),
                theme.radius.lg * 0.85,
                server,
                (&initial, TextStyle::new(9.0, 600.0, 1.0)),
                1.0,
            );
        }
    }

    /// Its tile, whose pointer and focus are `response`'s: the mentions of
    /// its servers, the edge pill for the `active` one and the marker of the
    /// `own` call, while they are behind it. `carried` while the mouse holds
    /// it.
    #[allow(clippy::too_many_arguments)]
    pub fn tile(
        &self,
        ui: &Ui,
        app: &AppCtx,
        theme: &Theme,
        tile: Rect,
        response: &Response,
        active: Option<Uuid>,
        own: Option<Uuid>,
        carried: bool,
    ) {
        let id = self.look.id;
        let label = self.label();
        let badge = self.badge();
        let unread = badge.count > 0 || badge.dot;
        let holds =
            |server: Option<Uuid>| !self.open && self.servers.iter().any(|s| Some(s.id) == server);
        let is_active = holds(active);
        let calling = holds(own);

        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let mut about = shell::rail_folder_about(self.servers.len());
        if calling {
            about = format!("{about}. {}", shell::rail_own_label());
        }
        if let Some(unread) = common::unread_label(badge) {
            about = format!("{unread} {about}");
        }
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_expanded(self.open);
            node.set_description(about);
        });

        if response.secondary_clicked() || row_menu::menu_key(ui, response) {
            let owner = Owner::RailFolder(id, label.clone());
            row_menu::open(ui.ctx(), owner, tile, Some(response.id));
        }
        // The open menu takes the tooltip's place.
        if !carried && !row_menu::is_open_for(ui.ctx(), id) {
            let names: Vec<&str> = self.servers.iter().map(|s| s.name.as_str()).collect();
            let names = self.look.name.as_ref().map(|_| intl::and_list(&names));
            let summary = super::unread_summary(badge);
            Tooltip::new(&label)
                .detail(names.as_deref())
                .detail(summary.as_deref())
                .on_hover_or_focus(response, Side::Right);
        }

        self.face(ui, app, theme, tile);
        common::focus_visible(ui, response, tile, theme.radius.lg);
        if calling {
            super::call_marker(ui.painter(), theme, tile, super::Marker::Own, false, 1.0);
        }
        let rail_left = tile.left() - 10.0;
        super::pill(
            ui,
            ui.painter(),
            theme,
            Id::unique(("rail-pill", id)),
            rail_left,
            tile.center().y,
            is_active,
            response.hovered(),
            unread,
        );
        if is_active && unread {
            super::news_pill(ui.painter(), theme, rail_left, tile.center().y);
        }
        if badge.count > 0 {
            count_badge(
                ui.painter(),
                ui,
                tile.max + Vec2::splat(5.0),
                badge.count.min(u32::MAX as i64) as u32,
                Some(theme.c.rail),
            );
        }
    }
}
