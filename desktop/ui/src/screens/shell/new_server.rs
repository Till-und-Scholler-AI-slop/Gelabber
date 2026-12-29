//! "Server hinzufügen" and "Server erstellen": a name and a word for what
//! the server starts with.

use egui::{Id, Sense, Ui, pos2, vec2};
use gelabber_client::{Channel, ChannelKind, OpState, StarterLayout};
use gelabber_i18n::{common, servers};
use uuid::Uuid;

use super::state::{self, Dialog};
use super::{dialogs, join, overlays};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::rules;
use crate::screens::settings::controls;
use crate::task::Pending;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{Button, Link, Modal, TextField, modal};

/// Characters of a server's name.
const NAME_MAX: usize = 100;
/// The layout chosen at first, and the one that is listed last.
const FRIENDS: &str = "friends";
const EMPTY: &str = "empty";

/// What a new server starts with (GEL-142).
pub enum Structure {
    /// One of the layouts the server offers. While `layouts` is empty
    /// (loading, failed) it gets the usual channels.
    Starter {
        layouts: Vec<StarterLayout>,
        load: Option<Pending<Vec<StarterLayout>>>,
        chosen: usize,
    },
    /// What the template link with this code holds.
    Link(String),
    /// The usual channels: someone's first server.
    Usual,
}

impl Structure {
    fn starter(app: &AppCtx) -> Self {
        let http = app.client.http().clone();
        Self::Starter {
            layouts: Vec::new(),
            load: Some(Pending::spawn(app.client, async move {
                http.starter_layouts().await.unwrap_or_default()
            })),
            chosen: 0,
        }
    }

    fn settle(&mut self) {
        if let Self::Starter {
            layouts,
            load,
            chosen,
        } = self
            && let Some(mut found) = crate::task::poll(load)
        {
            found.sort_by_key(|layout| layout.id == EMPTY);
            *chosen = found.iter().position(|l| l.id == FRIENDS).unwrap_or(0);
            *layouts = found;
        }
    }

    /// The new server's `template`.
    fn template(&self) -> Option<&str> {
        match self {
            Self::Link(code) => Some(code),
            Self::Starter {
                layouts, chosen, ..
            } => layouts.get(*chosen).map(|layout| layout.id.as_str()),
            Self::Usual => None,
        }
    }
}

/// A server being made: its name, what it starts with and how that goes.
pub struct Form {
    pub name: String,
    pub error: Option<String>,
    structure: Structure,
    /// "create_server" was sent; the answer opens the server.
    sent: bool,
}

impl Form {
    /// The first server, called `name` until its owner says otherwise.
    pub fn first(name: String) -> Self {
        Self::with(name, Structure::Usual)
    }

    fn with(name: String, structure: Structure) -> Self {
        Self {
            name,
            error: None,
            structure,
            sent: false,
        }
    }

    pub fn pending(&self) -> bool {
        self.sent
    }

    /// Makes the server, or says at the field why not.
    pub fn create(&mut self, app: &AppCtx) {
        if self.sent {
            return;
        }
        self.error =
            rules::validate_name(&self.name).map(|code| rules::field_message("name", code));
        if self.error.is_none() {
            let name = self.name.trim();
            app.client.create_server(name, self.structure.template());
            self.sent = true;
        }
    }

    /// Takes the answer: the server once it is made.
    pub fn made(&mut self, ctx: &egui::Context, app: &AppCtx) -> Option<Uuid> {
        self.structure.settle();
        if !self.sent {
            return None;
        }
        match app.client.with_state(|s| s.op("create_server").cloned()) {
            Some(OpState::Done) => {}
            Some(OpState::Failed(error)) => {
                let failure = rules::Failure::from_api(&error);
                self.error = Some(rules::failure_message(&failure, chrono::Utc::now()));
                self.sent = false;
                return None;
            }
            _ => return None,
        }
        app.client.clear_op("create_server");
        // The newest server is the one just made.
        let (server, first, user) = app.client.with_state(|s| {
            let server = s.servers.last()?.id;
            let text = first_channel(s.detail(server)?, ChannelKind::Text).map(|c| c.id);
            Some((server, text, s.me().map(|m| m.id)))
        })?;
        if let Some(first) = first {
            state::remember(ctx, user, |m| {
                m.channels.insert(server, first);
            });
        }
        Some(server)
    }
}

/// The first channel of its kind, as the channel list has them.
pub fn first_channel(
    detail: &gelabber_client::ServerDetail,
    kind: ChannelKind,
) -> Option<&Channel> {
    detail.channels.iter().find(|c| c.kind == kind)
}

/// "Server hinzufügen".
pub fn open_add(ctx: &egui::Context) {
    show(ctx, Dialog::Add);
}

/// "Server erstellen".
pub fn open_create(ctx: &egui::Context, app: &AppCtx) {
    open(ctx, Structure::starter(app));
}

/// "Server erstellen" with what the template link `code` holds (GEL-142).
pub fn open_from_template(ctx: &egui::Context, code: &str) {
    open(ctx, Structure::Link(code.to_owned()));
}

fn open(ctx: &egui::Context, structure: Structure) {
    let form = Form::with(String::new(), structure);
    show(ctx, Dialog::Create(form));
}

fn show(ctx: &egui::Context, dialog: Dialog) {
    overlays::opened(ctx);
    state::with(ctx, |s| s.dialog = Some(dialog));
}

/// "Server hinzufügen": the ways to one; false once it closes.
pub(super) fn choose(ui: &mut Ui, app: &mut AppCtx) -> bool {
    let ctx = ui.ctx().clone();
    let mut close = false;
    let output = Modal::new("add-server", servers::add_title()).step(0).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = space::S1;
            let create = way(ui, Icon::Plus, servers::create_title());
            // The dialog opens on its first control, as showModal does.
            if crate::widgets::field::mounted(ui.ctx(), Id::unique("gelabber-add-open")) {
                create.request_focus();
            }
            if create.clicked() {
                open_create(ui.ctx(), app);
            }
            if way(ui, Icon::Link, servers::join_title()).clicked() {
                join::open_chosen(ui.ctx());
            }
            // The way to them while the directory is off (GEL-150).
            if crate::screens::discover::own::any(ui.ctx(), app)
                && ui
                    .add(Link::new(servers::add_own_requests()).style(text::UI))
                    .clicked()
            {
                app.nav.navigate(&crate::route::Route::OwnRequests.path());
                close = true;
            }
        },
        None,
    );
    !(close || output.close_requested)
}

/// A row of [`choose`].
fn way(ui: &mut Ui, icon: Icon, label: &str) -> egui::Response {
    const HEIGHT: f32 = 48.0;
    const ICON: f32 = icons::LG;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    let fill = if response.hovered() {
        c.hover
    } else {
        c.surface
    };
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    let middle = rect.center().y;
    let at = pos2(rect.left() + space::S4, middle - ICON / 2.0);
    icons::paint(ui.painter(), icon, at, ICON, c.muted);
    let block = Block::single(ui, label, text::BODY.weight(600.0), c.text);
    let x = at.x + ICON + space::S3;
    block.paint(ui.painter(), pos2(x, middle - block.height() / 2.0));
    response
}

/// "Server erstellen"; false once it closes.
pub(super) fn dialog(ui: &mut Ui, app: &mut AppCtx, form: &mut Form) -> bool {
    let ctx = ui.ctx().clone();
    if let Some(server) = form.made(&ctx, app) {
        app.nav.navigate(&format!("/s/{server}"));
        return false;
    }
    let pending = form.pending();
    let from_link = matches!(form.structure, Structure::Link(_));
    let output = Modal::new("add-server", servers::create_title())
        .step(1)
        .dirty(!form.name.is_empty())
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = space::S5;
                let field = TextField::new("server-name", &mut form.name)
                    .label(servers::form_name_label())
                    .autofocus(true)
                    .char_limit(NAME_MAX)
                    .error(form.error.as_deref())
                    .show(ui);
                if field.response.changed() {
                    form.error = None;
                }
                if let Structure::Starter {
                    layouts, chosen, ..
                } = &mut form.structure
                    && !layouts.is_empty()
                {
                    let names: Vec<&str> = layouts.iter().map(|l| l.name.as_str()).collect();
                    let picked =
                        controls::chips_wrapped(ui, "starter", &names, *chosen, control::SM);
                    if let Some(picked) = picked.filter(|_| !pending) {
                        *chosen = picked;
                    }
                }
                let main = Button::new(servers::form_create())
                    .primary()
                    .pending(pending.then_some(servers::form_creating()));
                let back = (!from_link).then(|| Button::new(common::back()).ghost());
                let pressed = modal::buttons(ui, main, back);
                if field.submitted || pressed.main.clicked() {
                    form.create(app);
                }
                pressed
            },
            None,
        );
    let pressed = output.inner;
    if pressed.side.is_some_and(|back| back.clicked()) {
        dialogs::open_add(&ctx);
        return false;
    }
    !(pressed.cancel.clicked() || output.close_requested)
}
