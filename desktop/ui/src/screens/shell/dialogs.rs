//! The shell's dialogs (components/ServerDialogs.tsx, InviteDialog.tsx,
//! NewMessageDialog.tsx, ConfirmHost.tsx): add, create and join a server,
//! the invite link, channel and category forms, delete confirmations and
//! "Neue Nachricht". One is open at a time; [`show`] draws it.

use egui::{Color32, Id, Rect, Stroke, StrokeKind, Ui, Vec2, pos2};
use gelabber_client::{
    ApiError, AudioQuality, Category, CategoryPatch, Channel, ChannelKind, ChannelPatch, Client,
    ContentWarning, ForumTagChanges, Invite, NewChannel, OpState, PostCard, ServerDetail,
    StarterLayout,
};
use gelabber_i18n::{Text, dms, forums, servers, shell};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use uuid::Uuid;

use super::access::{Edit, List, Selection};
use super::common::{self, line, paint_mid};
use super::content_notice;
use super::forum_tags::TagsEdit;
use super::invite_roles;
use super::new_channel;
use super::overlays::picker::{PickerState, Row, RowIcon};
use super::people::Candidate;
pub use super::state::InviteState;
use super::state::{
    self, AddStep, Created, Dialog, NewMessage, NewPicture, PickedPicture, Structure, Terms,
};
use super::state::{ChannelAccess, TopicEdit, VoiceEdit, VoiceSettings, WarningEdit};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::route::Route;
use crate::rules;
use crate::screens::chat::forum;
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::message_text;
use crate::screens::server_settings::webhooks::Webhooks;
use crate::screens::settings::controls::{self, ImageEvent, ImageFlow};
use crate::task::Pending;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::crop::CropTarget;
use crate::widgets::{Button, FormError, InlineStatus, Link, Modal, StatusTone, TextField};

const EXPIRY: [(Text, Option<u32>); 4] = [
    (servers::terms_expiry_hour, Some(1)),
    (servers::terms_expiry_day, Some(24)),
    (servers::terms_expiry_week, Some(168)),
    (servers::terms_expiry_never, None),
];
const USES: [(Text, Option<u32>); 4] = [
    (|| "1", Some(1)),
    (|| "5", Some(5)),
    (|| "25", Some(25)),
    (servers::terms_uses_unlimited, None),
];

pub fn open_add(ctx: &egui::Context, step: AddStep) {
    open_new_server(ctx, step, Structure::default());
}

/// "Server erstellen" with what the template link `code` holds (GEL-142).
pub fn open_from_template(ctx: &egui::Context, code: &str) {
    let structure = Structure::Link(code.to_owned());
    open_new_server(ctx, AddStep::Create, structure);
}

fn open_new_server(ctx: &egui::Context, step: AddStep, structure: Structure) {
    super::overlays::opened(ctx);
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::Add {
            step,
            name: String::new(),
            structure,
            picture: NewPicture::default(),
            code: String::new(),
            error: None,
            sent: false,
        });
    });
}

/// "Zu {server} einladen": shows an own link from before with the default
/// terms as it opens, else creates one.
pub fn open_invite(ctx: &egui::Context, server: Uuid, name: &str) {
    super::overlays::opened(ctx);
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::Invite(Box::new(InviteState::new(server, name))));
    });
}

pub fn open_channel(
    ctx: &egui::Context,
    server: Uuid,
    editing: Option<&Channel>,
    category: Option<Uuid>,
) {
    let name = editing.map(|c| c.name().to_owned()).unwrap_or_default();
    let id = editing.map(|c| c.id);
    show_channel_form(ctx, server, id, editing, name, category);
}

/// "Neuer Beitrag" in a forum (GEL-272).
pub(crate) fn open_new_post(ctx: &egui::Context, server: Uuid, forum: Uuid) {
    super::overlays::opened(ctx);
    state::with(ctx, |s| {
        let draft = forum::new_post::Draft::new(server, forum);
        s.dialog = Some(Dialog::NewPost(Box::new(draft)));
    });
}

/// The post that is being written, for a test to reach into.
#[cfg(test)]
pub(crate) fn with_new_post(ctx: &egui::Context, f: impl FnOnce(&mut forum::new_post::Draft)) {
    state::with(ctx, |s| match &mut s.dialog {
        Some(Dialog::NewPost(draft)) => f(draft),
        _ => panic!("no new post is open"),
    });
}

/// Another title or other tags for a post.
pub(crate) fn open_post_edit(ctx: &egui::Context, post: &PostCard, part: forum::edit::Part) {
    super::overlays::opened(ctx);
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::PostEdit(forum::edit::Edit::new(post, part)));
    });
}

/// The create dialog with what `source` has (GEL-178).
pub(super) fn open_duplicate(ctx: &egui::Context, app: &AppCtx, server: Uuid, source: &Channel) {
    let name = app.client.with_state(|s| {
        let channels = s.detail(server).map(|d| d.channels.as_slice());
        new_channel::copy_name(source, channels.unwrap_or_default())
    });
    show_channel_form(ctx, server, None, Some(source), name, None);
}

/// The channel dialog with what `source` has, under `name`; without a source
/// a new channel in `category`.
fn show_channel_form(
    ctx: &egui::Context,
    server: Uuid,
    editing: Option<Uuid>,
    source: Option<&Channel>,
    name: String,
    category: Option<Uuid>,
) {
    super::overlays::opened(ctx);
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::Channel {
            server,
            editing,
            kind: source.map_or(ChannelKind::Text, |c| c.kind),
            name: name.clone(),
            category: source.map_or(category, |c| c.category_id),
            error: None,
            initial_name: name,
            access: Box::new(ChannelAccess {
                value: source.and_then(|c| List::See.of(c)),
                talk: source.and_then(|c| List::talk(c.kind == ChannelKind::Voice).of(c)),
                member_query: String::new(),
                initial: source.and_then(|c| List::See.of(c)),
                initial_talk: source.and_then(|c| List::talk(c.kind == ChannelKind::Voice).of(c)),
            }),
            voice_edit: source.and_then(VoiceSettings::of).map(|settings| {
                Box::new(VoiceEdit {
                    value: settings.clone(),
                    initial: settings,
                    error: false,
                })
            }),
            topic: Box::new(TopicEdit {
                saved: source.and_then(|c| c.topic.clone()).unwrap_or_default(),
                ..TopicEdit::default()
            }),
            warning: WarningEdit {
                value: source.and_then(|c| c.content_warning),
                initial: source.and_then(|c| c.content_warning),
            },
            tags: Box::new(TagsEdit::of(source, editing.is_none())),
            webhooks: editing
                .filter(|_| source.is_some_and(|c| c.kind == ChannelKind::Text))
                .map(|channel| Box::new(Webhooks::of_channel(channel))),
            follow: source.is_none(),
        });
    });
}

pub fn open_category(ctx: &egui::Context, server: Uuid, editing: Option<&Category>) {
    super::overlays::opened(ctx);
    let access = editing.and_then(|c| List::See.of_category(c));
    let talk = editing.and_then(|c| List::Talk.of_category(c));
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::Category {
            server,
            editing: editing.map(|c| c.id),
            name: editing.map(|c| c.name().to_owned()).unwrap_or_default(),
            error: None,
            access: access.clone(),
            talk: talk.clone(),
            initial_name: editing.map(|c| c.name().to_owned()).unwrap_or_default(),
            initial_access: access,
            initial_talk: talk,
            apply: false,
        });
    });
}

/// Asked through the confirm host, which starts on "Abbrechen".
pub fn confirm_delete_channel(ctx: &egui::Context, server: Uuid, channel: &Channel) {
    super::overlays::ask(
        ctx,
        super::overlays::Question::danger(
            shell::channels_delete_channel_title(channel.name()),
            Some(shell::channels_delete_channel_message()),
            shell::channels_delete_channel_confirm(),
            super::overlays::ConfirmAction::DeleteChannel {
                server,
                channel: channel.id,
            },
        ),
    );
}

pub fn confirm_delete_category(ctx: &egui::Context, server: Uuid, category: &Category) {
    super::overlays::ask(
        ctx,
        super::overlays::Question::danger(
            shell::channels_delete_category_title(category.name()),
            Some(shell::channels_delete_category_message()),
            shell::channels_delete_category_confirm(),
            super::overlays::ConfirmAction::DeleteCategory {
                server,
                category: category.id,
            },
        ),
    );
}

pub fn open_new_message(ctx: &egui::Context) {
    open_new_message_to(ctx, "");
}

/// "Neue Nachricht" with `name` in its search; the DM opens at once when
/// exactly one person has that name (GEL-85).
pub fn open_new_message_to(ctx: &egui::Context, name: &str) {
    super::overlays::opened(ctx);
    let mut picker = PickerState::default();
    picker.query = name.to_owned();
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::NewMessage(NewMessage {
            picker,
            to: Some(name.to_owned()).filter(|name| !name.is_empty()),
            ..NewMessage::default()
        }));
    });
}

/// Draws the open dialog, if any.
pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    super::overlays::follow_route(ui.ctx(), app.client, app.nav.route());
    let Some(mut dialog) = state::with(ui.ctx(), |s| s.dialog.take()) else {
        return;
    };
    let keep = match &mut dialog {
        Dialog::Add {
            step,
            name,
            structure,
            picture,
            code,
            error,
            sent,
        } => add_server(ui, app, step, name, structure, picture, code, error, sent),
        Dialog::Invite(invite) => {
            let keep = invite_dialog(ui, app, invite);
            if !keep {
                close_invite(app.client, invite);
            }
            keep
        }
        Dialog::Channel {
            server,
            editing,
            kind,
            name,
            category,
            error,
            initial_name,
            access,
            voice_edit,
            topic,
            warning,
            tags,
            webhooks,
            follow,
        } => channel_dialog(
            ui,
            app,
            *server,
            *editing,
            kind,
            name,
            category,
            error,
            initial_name,
            access,
            voice_edit.as_deref_mut(),
            topic,
            warning,
            tags,
            webhooks.as_deref_mut(),
            follow,
        ),
        Dialog::Category {
            server,
            editing,
            name,
            error,
            access,
            talk,
            initial_name,
            initial_access,
            initial_talk,
            apply,
        } => category_dialog(
            ui,
            app,
            *server,
            *editing,
            CategoryForm {
                name,
                error,
                access,
                talk,
                initial_name,
                initial_access,
                initial_talk,
                apply,
            },
        ),
        Dialog::CallStatus(edit) => super::call_status::dialog(ui, app, edit),
        Dialog::Event(event) => super::events::dialog(ui, app, event),
        Dialog::ServerProfile(edit) => super::server_profile::dialog(ui, app, edit),
        Dialog::RoleChoice(edit) => super::role_choice::dialog(ui, app, *edit),
        Dialog::Rules(reading) => super::rules::dialog(ui, app, reading),
        Dialog::RailFolder(edit) => super::rail::folder_dialog::dialog(ui, app, edit),
        Dialog::Group(group) => super::groups::dialog(ui, app, group),
        Dialog::NewMessage(form) => new_message(ui, app, form),
        Dialog::NewPost(draft) => forum::new_post::dialog(ui, app, draft),
        Dialog::PostEdit(edit) => forum::edit::dialog(ui, app, edit),
    };
    if keep {
        let dropped = state::with(ui.ctx(), |s| {
            // A dialog opened from inside this one wins.
            if s.dialog.is_none() {
                s.dialog = Some(dialog);
                None
            } else {
                Some(dialog)
            }
        });
        if let Some(Dialog::Invite(invite)) = dropped {
            close_invite(app.client, &invite);
        }
    }
}

/// A right-aligned row of buttons at the end of a dialog body.
fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 36.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            add(ui);
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn add_server(
    ui: &mut Ui,
    app: &mut AppCtx,
    step: &mut AddStep,
    name: &mut String,
    structure: &mut Structure,
    picture: &mut NewPicture,
    code: &mut String,
    error: &mut Option<String>,
    sent: &mut bool,
) -> bool {
    let ctx = ui.ctx().clone();
    let title = match step {
        AddStep::Choose => servers::add_title(),
        AddStep::Create => servers::create_title(),
        AddStep::Join => servers::join_title(),
    };
    let op = app.client.with_state(|s| s.op("create_server").cloned());
    let pending = *sent && matches!(op, Some(OpState::Pending));
    if *sent {
        match &op {
            Some(OpState::Done) => {
                // The newest server is the one just made.
                let made = app.client.with_state(|s| {
                    s.servers.last().map(|v| {
                        let first = s
                            .detail(v.id)
                            .and_then(|d| d.channels.iter().find(|c| c.kind == ChannelKind::Text))
                            .map(|c| c.id);
                        (v.id, v.name.clone(), first, s.me().map(|m| m.id))
                    })
                });
                app.client.clear_op("create_server");
                if let Some((id, server_name, first, user)) = made {
                    if let Some(first) = first {
                        state::remember(&ctx, user, |m| {
                            m.channels.insert(id, first);
                        });
                    }
                    state::with(&ctx, |s| s.invite_prompt = Some((id, server_name)));
                    app.nav.navigate(&format!("/s/{id}"));
                }
                return false;
            }
            Some(OpState::Failed(e)) => {
                *error = Some(rules::failure_message(
                    &rules::Failure::from_api(e),
                    chrono::Utc::now(),
                ));
                *sent = false;
            }
            _ => {}
        }
    }
    // Without an answer the form makes the usual server, as it says.
    if *step == AddStep::Create {
        structure.load(app);
    }
    let mut close = false;
    let output = Modal::new("add-server", title)
        .dirty(
            !name.is_empty() || !code.is_empty() || picture.picked.is_some() || structure.changed(),
        )
        .covered(picture.flow.as_ref().is_some_and(ImageFlow::shows_dialog))
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = 20.0;
                match step {
                    AddStep::Choose => {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let create = choice(
                            ui,
                            Icon::Plus,
                            servers::create_title(),
                            servers::create_hint(),
                        );
                        // The dialog opens on its first control, as showModal does.
                        if crate::widgets::field::mounted(ui.ctx(), Id::unique("gelabber-add-open"))
                        {
                            create.request_focus();
                        }
                        if create.clicked() {
                            *step = AddStep::Create;
                        }
                        let hint = servers::join_hint();
                        if choice(ui, Icon::Link, servers::join_title(), hint).clicked() {
                            *step = AddStep::Join;
                        }
                        // The way to them while the directory is off
                        // (GEL-150).
                        if crate::screens::discover::own::any(ui.ctx(), app)
                            && ui
                                .add(Link::new(servers::add_own_requests()).style(text::UI))
                                .clicked()
                        {
                            app.nav.navigate(&crate::route::Route::OwnRequests.path());
                            close = true;
                        }
                    }
                    AddStep::Create => {
                        let field = TextField::new("server-name", name)
                            .label(servers::form_name_label())
                            .autofocus(true)
                            .char_limit(100)
                            .hint(structure.usual().then(servers::create_hint))
                            .error(error.as_deref())
                            .show(ui);
                        if field.response.changed() {
                            *error = None;
                        }
                        let mut submit = field.submitted;
                        if let Structure::Starter {
                            layouts, chosen, ..
                        } = &mut *structure
                            && !layouts.is_empty()
                        {
                            layout_field(ui, layouts, chosen, pending);
                        }
                        picture_field(ui, picture, name, pending);
                        buttons(ui, |ui| {
                            submit |= ui
                                .add(
                                    Button::new(servers::form_create())
                                        .primary()
                                        .pending(pending.then_some(servers::form_creating())),
                                )
                                .clicked();
                            let from_link = matches!(structure, Structure::Link(_));
                            let back = if from_link {
                                gelabber_i18n::common::cancel()
                            } else {
                                gelabber_i18n::common::back()
                            };
                            if ui.add(Button::new(back).ghost()).clicked() {
                                close = from_link;
                                *step = AddStep::Choose;
                            }
                        });
                        if submit && !pending {
                            match rules::validate_name(name) {
                                Some(code) => *error = Some(rules::field_message("name", code)),
                                None => {
                                    let picture = picture.picked.as_ref();
                                    app.client.create_server(
                                        name.trim(),
                                        structure.template(),
                                        picture.map(|p| (p.data.clone(), p.kind)),
                                    );
                                    *sent = true;
                                }
                            }
                        }
                    }
                    AddStep::Join => {
                        let example = servers::join_example(
                            &app.client.http().invite_link(EXAMPLE_CODE),
                            EXAMPLE_CODE,
                        );
                        let field = TextField::new("join-invite", code)
                            .label(servers::join_input_label())
                            .placeholder(servers::join_input_placeholder())
                            .autofocus(true)
                            .hint(Some(&example))
                            .error(error.as_deref())
                            .show(ui);
                        if field.response.changed() {
                            *error = None;
                        }
                        let mut submit = field.submitted;
                        let parsed = read_link(app.client.http(), code);
                        if let (Some(_), Err(InviteError::Foreign(Some(invite)))) =
                            (&error, &parsed)
                        {
                            let label = servers::join_open_foreign(&invite.host);
                            let button = Button::new(&label)
                                .external()
                                .max_width(ui.available_width());
                            if ui.add(button).clicked() {
                                crate::platform::open_link(ui.ctx(), &invite.url);
                            }
                        }
                        if discover_link(ui, app) {
                            close = true;
                        }
                        buttons(ui, |ui| {
                            submit |= ui
                                .add(Button::new(gelabber_i18n::common::next()).primary())
                                .clicked();
                            if ui
                                .add(Button::new(gelabber_i18n::common::back()).ghost())
                                .clicked()
                            {
                                *step = AddStep::Choose;
                            }
                        });
                        if submit {
                            match parsed {
                                Ok(linked) => {
                                    app.nav.navigate(&linked.path());
                                    close = true;
                                }
                                Err(e) => *error = Some(e.message().to_owned()),
                            }
                        }
                    }
                }
            },
            None,
        );
    if let Some(flow) = picture.flow.take() {
        let (next, event) = flow.step(&ctx);
        picture.flow = next;
        match event {
            None | Some(ImageEvent::Applied) => {}
            Some(ImageEvent::Ready(data, kind)) => match crate::images::decode(&data) {
                Some(image) => {
                    let shown = ctx.load_texture("new-server", image, egui::TextureOptions::LINEAR);
                    picture.picked = Some(PickedPicture { data, kind, shown });
                }
                None => picture.error = Some(controls::unreadable()),
            },
            Some(ImageEvent::Failed(message)) => picture.error = Some(message),
        }
    }
    !(close || output.close_requested)
}

/// "Vorlage": the starter layouts, each with its channels and roles.
fn layout_field(ui: &mut Ui, layouts: &[StarterLayout], chosen: &mut String, busy: bool) {
    let color = Theme::of(ui.ctx()).c.text;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        text::label(ui, servers::create_layout(), text::UI, color);
        for StarterLayout { id, name, layout } in layouts {
            let holds = crate::screens::layout_preview::summary(layout);
            let checked = chosen == id;
            if super::overlays::notify::radio_card(ui, name, Some(&holds), checked, busy) {
                chosen.clone_from(id);
            }
        }
    });
}

/// "Serverbild (optional)": the tile as the rail will show it, the way to
/// choose a picture and, with one, to take it away.
fn picture_field(ui: &mut Ui, picture: &mut NewPicture, name: &str, busy: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        text::label(ui, servers::create_picture(), text::UI, c.text);
        controls::row(ui, 12.0, 44.0, |ui| {
            let (tile, _) = ui.allocate_exact_size(Vec2::splat(44.0), egui::Sense::hover());
            let round = corner(theme.radius.lg * 2.2);
            match &picture.picked {
                Some(picked) => {
                    let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    let face = egui::epaint::RectShape::filled(tile, round, egui::Color32::WHITE);
                    ui.painter().add(face.with_texture(picked.shown.id(), all));
                }
                None => {
                    ui.painter().rect_filled(tile, round, c.surface);
                    if !name.trim().is_empty() {
                        let letters = crate::initials::tile_initials(name);
                        let style = TextStyle::new(15.0, 600.0, 1.0);
                        let block = Block::single(ui, &letters, style, c.text);
                        block.paint(ui.painter(), tile.center() - block.size() / 2.0);
                    }
                }
            }
            let pick = Button::new(servers::create_pick_picture())
                .small()
                .disabled(busy);
            if ui.add(pick).clicked() && !busy && picture.flow.is_none() {
                picture.error = None;
                picture.flow = Some(ImageFlow::pick(
                    ui.ctx(),
                    gelabber_i18n::server_settings::icon_pick_label(),
                    CropTarget::SERVER_IMAGE,
                ));
            }
            if picture.picked.is_some() {
                let remove = Button::new(gelabber_i18n::common::remove())
                    .small()
                    .ghost()
                    .disabled(busy);
                if ui.add(remove).clicked() && !busy {
                    picture.picked = None;
                }
            }
        });
        if let Some(error) = &picture.error {
            ui.add(FormError::new(error));
        }
    });
}

/// `.add-server-choice`: icon, a 600 14px title and a muted line.
fn choice(ui: &mut Ui, icon: Icon, title: &str, detail: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.md, &theme);
    }
    ui.painter().rect(
        rect,
        corner(theme.radius.md),
        if hovered { c.hover } else { c.panel },
        Stroke::new(1.0, if hovered { c.accent } else { c.border_strong }),
        StrokeKind::Inside,
    );
    icons::paint(
        ui.painter(),
        icon,
        pos2(rect.left() + 17.0, rect.top() + 13.0 + 2.0),
        20.0,
        c.accent_text,
    );
    let strong = Block::single(ui, title, text::TITLE_SM.size(14.0), c.text);
    let small = Block::single(ui, detail, text::META, c.muted);
    let x = rect.left() + 17.0 + 20.0 + 12.0;
    let h = strong.height() + 2.0 + small.height();
    let top = rect.top() + (64.0 - h) / 2.0;
    strong.paint(ui.painter(), pos2(x, top));
    small.paint(ui.painter(), pos2(x, top + strong.height() + 2.0));
    response
}

/// The code in the example under the join field.
const EXAMPLE_CODE: &str = "abcd2345efgh";

/// "Keine Einladung? Server entdecken", only once the instance answered
/// that its directory is on. True when it led to Entdecken.
pub fn discover_link(ui: &mut Ui, app: &mut AppCtx) -> bool {
    if crate::screens::discover::enabled(ui.ctx(), app) != Some(true) {
        return false;
    }
    let clicked = ui
        .add(Link::new(servers::join_discover()).style(text::UI))
        .clicked();
    if clicked {
        app.nav.navigate("/discover");
    }
    clicked
}

/// An invite or a template link of another instance, to open in the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignInvite {
    /// To show, as the browser resolves it: punycode for letters outside
    /// ASCII, so a look-alike name shows. A long one loses its start, as
    /// its end says whose it is.
    pub host: String,
    /// Only scheme, host and code of what was entered.
    pub url: String,
}

/// An invite or a template link (GEL-142) of this instance, by its code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Linked {
    Invite(String),
    Template(String),
}

impl Linked {
    /// The page it opens.
    pub fn path(&self) -> String {
        match self {
            Self::Invite(code) => Route::Invite(code.clone()),
            Self::Template(code) => Route::Template(code.clone()),
        }
        .path()
    }
}

const HOST_SHOWN: usize = 32;

/// Why an input is no invite of this instance (`InviteInputError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InviteError {
    Empty,
    Invalid,
    /// Another instance's; the invite only for
    /// `http(s)://<host>/invite/<code>` and `…/template/<code>`.
    Foreign(Option<ForeignInvite>),
}

impl InviteError {
    /// `inviteInputMessage`.
    pub fn message(&self) -> &'static str {
        match self {
            Self::Empty => servers::join_error_empty(),
            Self::Invalid => servers::join_error_invalid(),
            Self::Foreign(_) => servers::join_error_foreign(),
        }
    }
}

/// [`parse_invite`] on the instance the app is signed in to.
pub fn read_link(http: &gelabber_client::Http, input: &str) -> Result<Linked, InviteError> {
    parse_invite(input, &http.invite_link("x"))
}

/// `parseInvite`: a full link, a link without scheme, `/invite/<code>` or
/// the bare 12-character code; also a template's link, but not its bare
/// code, which looks like an invite's.
pub(super) fn parse_invite(input: &str, own_link: &str) -> Result<Linked, InviteError> {
    let value = input.trim();
    if value.is_empty() {
        return Err(InviteError::Empty);
    }
    let bare = |v: &str| {
        let code = v.to_lowercase();
        let ok = code.chars().count() == 12
            && code
                .chars()
                .all(|c| "abcdefghjkmnpqrstuvwxyz23456789".contains(c));
        if ok {
            Ok(code)
        } else {
            Err(InviteError::Invalid)
        }
    };
    let from_path = |path: &str| {
        let path = path.strip_suffix('/').unwrap_or(path);
        if let Some(code) = path.strip_prefix("/invite/") {
            bare(code).map(Linked::Invite)
        } else if let Some(code) = path.strip_prefix("/template/") {
            bare(code).map(Linked::Template)
        } else {
            Err(InviteError::Invalid)
        }
    };
    if value.starts_with('/') {
        return from_path(value);
    }
    let own = url::Url::parse(own_link).ok();
    let lower = value.to_lowercase();
    let with_scheme = lower.starts_with("http://") || lower.starts_with("https://");
    let url = if with_scheme {
        Some(url::Url::parse(value).map_err(|_| InviteError::Invalid)?)
    } else if (value.contains("/invite/") || value.contains("/template/"))
        && !value.contains(char::is_whitespace)
        && value.split('/').next().is_some_and(|h| h.contains('.'))
    {
        let scheme = own.as_ref().map_or("https", |u| u.scheme());
        Some(url::Url::parse(&format!("{scheme}://{value}")).map_err(|_| InviteError::Invalid)?)
    } else {
        None
    };
    match url {
        Some(url) => {
            let host = |u: &url::Url| {
                format!(
                    "{}{}",
                    u.host_str().unwrap_or(""),
                    u.port().map(|p| format!(":{p}")).unwrap_or_default()
                )
            };
            let linked = from_path(url.path());
            if own.as_ref().is_none_or(|o| host(o) == host(&url)) {
                return linked;
            }
            Err(InviteError::Foreign(
                linked.ok().filter(|_| with_scheme).map(|linked| {
                    let host = host(&url);
                    ForeignInvite {
                        url: format!("{}://{host}{}", url.scheme(), linked.path()),
                        // ASCII, as `url` keeps every host.
                        host: match host.len().checked_sub(HOST_SHOWN) {
                            None | Some(0) => host,
                            Some(over) => format!("…{}", &host[over + 1..]), // i18n-ok
                        },
                    }
                }),
            ))
        }
        None => bare(value).map(Linked::Invite),
    }
}

/// `rolesNote`: " · vergibt 2 Rollen", or nothing for a link without roles.
fn roles_note(terms: &Terms) -> String {
    match terms.roles.len() {
        0 => String::new(),
        n => format!(" · {}", servers::terms_roles(n as u64)),
    }
}

/// `termsSummary`: "gültig 7 Tage · unbegrenzt nutzbar · vergibt 2 Rollen".
fn summary(terms: &Terms) -> String {
    let expiry = match EXPIRY[terms.expiry].1 {
        None => servers::terms_valid_forever().to_owned(),
        Some(_) => servers::terms_valid_for(EXPIRY[terms.expiry].0()),
    };
    let uses = match USES[terms.uses].1 {
        None => servers::terms_uses_unlimited_note().to_owned(),
        Some(n) => servers::terms_uses_limited(u64::from(n)),
    };
    format!("{expiry} · {uses}{}", roles_note(terms))
}

/// A link with `terms`; one that newer terms superseded while it was made
/// is revoked at once, as nobody saw it (also after the dialog closed).
fn create_invite(app: &AppCtx, s: &InviteState, terms: Terms) -> Pending<Created> {
    let http = app.client.http().clone();
    let (hours, uses) = (EXPIRY[terms.expiry].1, USES[terms.uses].1);
    let roles: Vec<Uuid> = terms.roles.iter().copied().collect();
    let (server, latest) = (s.server, s.latest.clone());
    let request = latest.fetch_add(1, Ordering::SeqCst) + 1;
    Pending::spawn(app.client, async move {
        let result = http.create_invite(server, uses, hours, &roles).await;
        if let Ok(invite) = &result
            && latest.load(Ordering::SeqCst) != request
        {
            let _ = http.revoke_invite(&invite.code).await;
        }
        (terms, result)
    })
}

/// A link's lifetime in whole hours (`None`: never expires). Rounded: the
/// API sets `expires_at` from its own clock, `created_at` from the
/// database's (inviteTerms.ts `termsOf`).
fn lifetime_hours(invite: &Invite) -> Option<i64> {
    invite
        .expires_at
        .map(|at| ((at - invite.created_at).num_milliseconds() as f64 / 3_600_000.0).round() as i64)
}

/// The first of `own` (newest first) made with `terms`: the same lifetime,
/// use limit and roles (inviteTerms.ts `ownLink`). A link with roles never
/// passes for one without.
fn own_link<'a>(own: &'a [Invite], terms: &Terms) -> Option<&'a Invite> {
    let hours = EXPIRY[terms.expiry].1.map(i64::from);
    let uses = USES[terms.uses].1.map(i64::from);
    own.iter().find(|invite| {
        lifetime_hours(invite) == hours
            && invite.max_uses.map(i64::from) == uses
            && invite.role_ids.iter().copied().collect::<BTreeSet<_>>() == terms.roles
    })
}

/// Puts a link from `own` on screen; a link for other terms still on its
/// way revokes itself. Returns the replaced link's code to revoke.
fn reuse(s: &mut InviteState, invite: Invite, terms: Terms) -> Option<String> {
    s.latest.fetch_add(1, Ordering::SeqCst);
    s.creating = None;
    let revoke = s
        .invite
        .take()
        .and_then(|(old, _)| (s.made && !s.handed_out).then_some(old.code));
    s.invite = Some((invite, terms.clone()));
    s.terms = terms;
    s.made = false;
    s.handed_out = false;
    s.error = None;
    s.status = None;
    revoke
}

/// A link with `terms` on screen: an own one from before, else a new one.
/// Returns a replaced link's code to revoke.
fn want(app: &AppCtx, s: &mut InviteState, terms: Terms) -> Option<String> {
    let before = s
        .own
        .as_deref()
        .and_then(|own| own_link(own, &terms))
        .cloned();
    match before {
        Some(invite) => reuse(s, invite, terms),
        None => {
            s.creating = Some(create_invite(app, s, terms));
            None
        }
    }
}

/// What a change of the chips asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retarget {
    /// The own links are not known yet: nothing is made before they are,
    /// or a link from before with these terms would be passed over.
    Wait,
    /// Back to the terms of the link on screen: it serves.
    Keep,
    /// A link with the new terms.
    Want,
}

fn retarget(s: &InviteState) -> Retarget {
    if s.own.is_none() {
        Retarget::Wait
    } else if s
        .invite
        .as_ref()
        .is_some_and(|(_, shown)| *shown == s.terms)
    {
        Retarget::Keep
    } else {
        Retarget::Want
    }
}

/// The dialog goes away: revokes what [`InviteState::leave`] names.
pub fn close_invite(client: &Client, s: &InviteState) {
    if let Some(code) = s.leave() {
        client.revoke_invite(&code);
    }
}

/// The line under the link, also what "Link kopiert · …" names: what is
/// left of a link from before, the terms of one made here.
fn link_line(s: &InviteState, now_ms: f64) -> String {
    match &s.invite {
        Some((invite, terms)) if !s.made => {
            let left = crate::screens::server_settings::invite_line(invite, now_ms);
            format!("{left}{}", roles_note(terms))
        }
        _ => summary(shown_terms(s)),
    }
}

/// Takes a finished link request: the new link with its terms, or on a
/// failure the chips go back to the link still shown. Returns the code of
/// a replaced link to revoke: only one made here that nobody copied.
fn settle(s: &mut InviteState, terms: Terms, result: Result<Invite, ApiError>) -> Option<String> {
    match result {
        Ok(invite) => {
            let mut revoke = None;
            if let Some((old, _)) = s.invite.take() {
                if s.made && !s.handed_out {
                    revoke = Some(old.code);
                }
                s.status = Some((
                    servers::invite_new_link(&summary(&terms)),
                    StatusTone::Neutral,
                ));
            }
            s.invite = Some((invite, terms.clone()));
            s.terms = terms;
            s.made = true;
            s.handed_out = false;
            s.error = None;
            revoke
        }
        Err(e) => {
            if let Some((_, shown)) = &s.invite {
                s.terms = shown.clone();
            }
            s.error = Some(rules::failure_message(
                &rules::Failure::from_api(&e),
                chrono::Utc::now(),
            ));
            None
        }
    }
}

/// The terms of the link shown (the chosen ones before there is one).
fn shown_terms(s: &InviteState) -> &Terms {
    s.invite.as_ref().map_or(&s.terms, |(_, terms)| terms)
}

/// Draws the invite dialog; `false` once it closes (then
/// [`close_invite`]). As it opens it asks once for the caller's own links;
/// the chips' terms show one of them, else a new link (decisions 4 to 6).
pub fn invite_dialog(ui: &mut Ui, app: &mut AppCtx, s: &mut InviteState) -> bool {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    if s.own.is_none() && s.looking.is_none() {
        let http = app.client.http().clone();
        let server = s.server;
        // A failed lookup (offline, a v0.15 server's 404) counts as no
        // links: the dialog makes one.
        s.looking = Some(Pending::spawn(app.client, async move {
            http.own_invites(server).await.unwrap_or_default()
        }));
    }
    if let Some(own) = crate::task::poll(&mut s.looking) {
        s.own = Some(own);
    }
    if s.own.is_some()
        && s.invite.is_none()
        && s.creating.is_none()
        && s.error.is_none()
        && let Some(code) = want(app, s, s.terms.clone())
    {
        app.client.revoke_invite(&code);
    }
    if let Some((terms, result)) = crate::task::poll(&mut s.creating)
        && let Some(code) = settle(s, terms, result)
    {
        app.client.revoke_invite(&code);
    }
    // Before the first link the lookup counts as making one.
    let creating = s.creating.is_some() || s.invite.is_none();
    let link = s
        .invite
        .as_ref()
        .map(|(i, _)| app.client.http().invite_link(&i.code))
        .unwrap_or_default();
    let title = servers::invite_title(&s.name);
    let output = Modal::new(("invite", s.server), &title).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            if s.invite.is_none()
                && let Some(error) = &s.error
            {
                let message = servers::invite_create_failed(error);
                ui.add(FormError::new(&message));
                if ui
                    .add(Button::new(gelabber_i18n::common::try_again()).small())
                    .clicked()
                {
                    s.error = None;
                }
                return;
            }
            // The link and "Link kopieren".
            let row_w = ui.available_width();
            let copy_label = servers::invite_copy();
            let copy_w = Block::single(ui, copy_label, text::UI.weight(600.0), c.text).width()
                + 16.0
                + 8.0
                + 34.0;
            let (row, _) = ui.allocate_exact_size(Vec2::new(row_w, 36.0), egui::Sense::hover());
            let field = Rect::from_min_size(row.min, Vec2::new(row_w - copy_w - 8.0, 36.0));
            let shown = if creating {
                servers::invite_making()
            } else {
                link.as_str()
            };
            link_box(ui, field, shown);
            let copy_rect = Rect::from_min_size(
                pos2(field.right() + 8.0, row.top()),
                Vec2::new(copy_w, 36.0),
            );
            let mut copy = ui.new_child(egui::UiBuilder::new().max_rect(copy_rect));
            let copy_button = copy.add(Button::new(copy_label).primary().icon(Icon::Copy));
            // `initialFocus` on "Link kopieren".
            if crate::widgets::field::mounted(ui.ctx(), Id::unique("gelabber-invite-open")) {
                copy_button.request_focus();
            }
            if copy_button.clicked() {
                if creating {
                    s.status = Some((servers::invite_making().into(), StatusTone::Neutral));
                } else if !link.is_empty() {
                    let (message, tone, copied) = crate::screens::chat::clipboard::copy_link(
                        ui.ctx(),
                        &link,
                        &link_line(s, s.opened_at),
                    );
                    s.handed_out |= copied;
                    s.status = Some((message, tone));
                }
            }
            match &s.status {
                Some((message, tone)) => {
                    ui.add(InlineStatus::new(Some(message), *tone));
                }
                None => {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(row_w, 20.0), egui::Sense::hover());
                    let block = Block::single(ui, &link_line(s, s.opened_at), text::META, c.muted);
                    paint_mid(ui.painter(), &block, r.left(), r.center().y);
                }
            }
            if s.error.is_some() && s.invite.is_some() {
                text::label(ui, servers::invite_replace_failed(), text::META, c.danger);
            }
            // Where new members need approval (GEL-153).
            let approval = app.client.with_state(|st| {
                let server = st.server(s.server);
                server.is_some_and(|server| server.join_approval)
            });
            if approval && matches!(&s.invite, Some((invite, _)) if !invite.admits_directly) {
                let note = servers::invite_leads_to_request();
                let shown = text::label(ui, note, text::META, c.muted);
                crate::widgets::announce(&shown, egui::Role::Label, note);
            }
            // "Neuer Link": a new link with the chips' terms, whatever the
            // member made before.
            if s.invite.is_some()
                && ui
                    .add(
                        Button::new(servers::invite_fresh())
                            .small()
                            .disabled(creating),
                    )
                    .clicked()
            {
                s.creating = Some(create_invite(app, s, s.terms.clone()));
            }
            // "Link-Optionen ändern".
            ui.add_space(4.0);
            let (r, _) =
                ui.allocate_exact_size(Vec2::new(row_w, 1.0 + 12.0 + 32.0), egui::Sense::hover());
            crate::widgets::hairline_h(ui.painter(), &theme, r.left()..=r.right(), r.top());
            let label = Block::single(ui, servers::invite_terms_editor(), text::UI, c.muted);
            let summary_rect = Rect::from_min_size(
                pos2(r.left(), r.top() + 13.0),
                Vec2::new(label.width() + 4.0 + 14.0, 32.0),
            );
            let response = common::click(ui, summary_rect, Id::unique("invite-terms"));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, servers::invite_terms_editor())
            });
            let color = if response.hovered() { c.text } else { c.muted };
            paint_mid(
                ui.painter(),
                &label,
                summary_rect.left(),
                summary_rect.center().y,
            );
            // The chevron points right while closed (`rotate: -90deg`).
            let chevron = pos2(summary_rect.right() - 14.0, summary_rect.center().y - 7.0);
            let turn = if s.terms_open { 0 } else { 3 };
            icons::paint_turned(ui.painter(), Icon::Chevron, chevron, 14.0, color, turn);
            if response.clicked() {
                s.terms_open = !s.terms_open;
            }
            if s.terms_open {
                // Column gap 8, margin-top 8; each caps label 8 more (the
                // panel's 12 after the summary already counts).
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                let mut changed = None;
                for (n, (caps, options, current, which)) in [
                    (
                        servers::invite_expires_after(),
                        EXPIRY.map(|o| o.0()),
                        s.terms.expiry,
                        0,
                    ),
                    (
                        servers::invite_uses_label(),
                        USES.map(|o| o.0()),
                        s.terms.uses,
                        1,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    if n > 0 {
                        ui.add_space(8.0);
                    }
                    text::label(ui, &caps.to_uppercase(), text::CAPS, c.muted);
                    super::overlays::row(ui, 32.0, 8.0, |ui| {
                        for (i, option) in options.iter().enumerate() {
                            if chip(ui, option, i == current).clicked() && i != current {
                                changed = Some((which, i));
                            }
                        }
                    });
                }
                let offered = invite_roles::offered(app, s.server);
                let toggled = if offered.is_empty() {
                    None
                } else {
                    ui.add_space(8.0);
                    let given = &s.terms.roles;
                    s.roles.show(ui, app, s.server, &offered, given)
                };
                if changed.is_some() || toggled.is_some() {
                    match changed {
                        Some((0, i)) => s.terms.expiry = i,
                        Some((_, i)) => s.terms.uses = i,
                        None => {}
                    }
                    if let Some(role) = toggled
                        && !s.terms.roles.remove(&role)
                    {
                        s.terms.roles.insert(role);
                    }
                    // Without a role that was deleted, or that the user may
                    // no longer give, since it was checked: the server would
                    // refuse the link.
                    s.terms
                        .roles
                        .retain(|id| offered.iter().any(|role| role.id == *id));
                    match retarget(s) {
                        // The lookup's answer takes the terms chosen by then.
                        Retarget::Wait => {}
                        // A link on its way for other terms revokes itself.
                        Retarget::Keep => {
                            s.latest.fetch_add(1, Ordering::SeqCst);
                            s.creating = None;
                        }
                        Retarget::Want => {
                            if let Some(code) = want(app, s, s.terms.clone()) {
                                app.client.revoke_invite(&code);
                            }
                        }
                    }
                }
            }
            let shown = (!creating).then_some(link.as_str());
            s.handed_out |= s.friends.show(ui, app, s.server, shown);
        },
        None,
    );
    !output.close_requested
}

/// A link in a read-only field (`.ui-field[readonly]`), cut with an
/// ellipsis.
pub(crate) fn link_box(ui: &Ui, field: Rect, link: &str) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect(
        field,
        corner(theme.radius.sm),
        c.surface,
        Stroke::new(1.0, c.border_strong),
        StrokeKind::Inside,
    );
    // `ui-monospace` 13px.
    let mono = TextStyle::new(13.0, 400.0, 1.5);
    let mut format = mono.format(c.text);
    format.font_id = egui::FontId::new(13.0, crate::fonts::mono_family());
    let mut job = egui::text::LayoutJob::single_section(link.to_owned(), format);
    job.wrap = egui::text::TextWrapping {
        max_width: field.width() - 22.0,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let block = Block::new(ui, job, mono);
    paint_mid(ui.painter(), &block, field.left() + 11.0, field.center().y);
}

/// `.ui-chip`: 32 tall, pill, accent border and selected fill when chosen.
pub(crate) fn chip(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let style = if selected {
        text::UI.weight(600.0)
    } else {
        text::UI
    };
    let block = Block::single(ui, label, style, c.text);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(block.width() + 26.0, 32.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let fill = if selected {
        c.selected
    } else if response.hovered() {
        c.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        rect,
        corner(theme.radius.full),
        fill,
        Stroke::new(1.0, if selected { c.accent } else { c.border_strong }),
        StrokeKind::Inside,
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.full, &theme);
    }
    paint_mid(ui.painter(), &block, rect.left() + 13.0, rect.center().y);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// "Wird gespeichert als #slug" (lower case, spaces/underscores → `-`).
pub(super) fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        let ch = match ch {
            ' ' | '_' => '-',
            '#' => continue,
            c => c.to_lowercase().next().unwrap_or(c),
        };
        if ch == '-' && out.ends_with('-') {
            continue;
        }
        out.push(ch);
    }
    out.trim_matches('-').to_owned()
}

#[allow(clippy::too_many_arguments)]
fn channel_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    editing: Option<Uuid>,
    kind: &mut ChannelKind,
    name: &mut String,
    category: &mut Option<Uuid>,
    error: &mut Option<String>,
    initial_name: &str,
    access: &mut ChannelAccess,
    voice_edit: Option<&mut VoiceEdit>,
    topic: &mut TopicEdit,
    warning: &mut WarningEdit,
    tags: &mut TagsEdit,
    webhooks: Option<&mut Webhooks>,
    follow: &mut bool,
) -> bool {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let title = if editing.is_some() {
        servers::channel_edit_title()
    } else {
        servers::channel_create_title()
    };
    // A server left meanwhile takes its dialog along.
    let Some(detail) = app.client.with_state(|s| s.detail(server).cloned()) else {
        return false;
    };
    let mut done = false;
    // An open category list takes Esc first, like the web's native select;
    // the access list's popover closes on its own Esc too.
    let select_id = Id::unique(("channel-category", server));
    let access_id = Id::unique(("channel-access", server));
    let members_id = access_id.with("members");
    let talk_id = Id::unique(("channel-talk", server));
    let quality_id = Id::unique(("channel-quality", server));
    let warning_id = Id::unique(("channel-warning", server));
    let roles_href = crate::screens::server_settings::roles_href(&detail.server);
    // A new channel starts with the chosen category's lists (GEL-95).
    if *follow {
        let chosen = detail.categories.iter().find(|x| Some(x.id) == *category);
        access.value = chosen.and_then(|x| List::See.of_category(x));
        access.talk = chosen.and_then(|x| List::Talk.of_category(x));
    }
    tags.takes_escape(&ctx);
    // Whoever manages the server; a v0.31 one has none (remove in v0.33).
    let mut webhooks = webhooks.filter(|_| {
        detail.webhooks && detail.server.can(gelabber_client::Permission::ManageServer)
    });
    if let Some(webhooks) = webhooks.as_deref_mut() {
        webhooks.poll(ui, app, server);
    }
    let webhooks_open = webhooks.as_deref().is_some_and(|w| w.covers(&ctx));
    for list in [
        select_id, access_id, members_id, talk_id, quality_id, warning_id,
    ] {
        if ctx.data(|d| d.get_temp::<bool>(list)).unwrap_or(false)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            ctx.data_mut(|d| d.insert_temp(list, false));
        }
    }
    // Lists that still show the category's are no input of the user's.
    let dirty = name.as_str() != initial_name
        || voice_edit.as_ref().is_some_and(|v| v.value != v.initial)
        || topic.text.dirty()
        || warning.value != warning.initial
        || kind.holds_posts() && tags.dirty()
        || !*follow
            && (!super::access::same(&access.value, &access.initial)
                || !super::access::same(&access.talk, &access.initial_talk));
    let modal = Modal::new(("channel-dialog", server), title)
        .dirty(dirty)
        .covered(topic.text.takes_esc() || tags.picking(&ctx) || webhooks_open);
    let output = modal.show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            if editing.is_none() {
                ui.vertical(|ui| {
                    // The legend sits 2px higher in its fieldset than a label.
                    ui.spacing_mut().item_spacing.y = 6.0;
                    text::label(ui, servers::channel_kind_legend(), text::UI, c.text);
                    kind_cards(ui, [ChannelKind::Text, ChannelKind::Voice], kind);
                    // A v0.31 server has neither (remove in v0.33).
                    if detail.forums {
                        ui.add_space(2.0);
                        kind_cards(ui, [ChannelKind::Forum, ChannelKind::Media], kind);
                    }
                });
            }
            let voice = *kind == ChannelKind::Voice;
            let forum = kind.holds_posts();
            let saved_as = (!voice)
                .then(|| slug(name))
                .filter(|s| !s.is_empty() && *s != name.trim())
                .map(|s| match forum {
                    true => forums::saved_as(&s),
                    false => servers::channel_saved_as(&s),
                });
            let in_use = new_channel::name_in_use(name, *kind, &detail.channels, editing)
                .then(|| servers::channel_name_in_use().to_owned());
            let hints: Vec<String> = [saved_as, in_use].into_iter().flatten().collect();
            let hint = hints.join(" · ");
            let field = TextField::new("channel-name", name)
                .label(servers::form_name_label())
                .autofocus(true)
                .char_limit(100)
                .hint((!hint.is_empty()).then_some(hint.as_str()))
                .error(error.as_deref())
                .show(ui);
            if field.response.changed() {
                *error = None;
            }
            let shown_topic = topic_field(ui, app, &detail, topic, forum);
            if forum {
                let me = app.client.with_state(|s| s.me().map(|me| me.id));
                tags.show(ui, me.unwrap_or_default(), app.images);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                text::label(ui, servers::channel_category_label(), text::UI, c.text);
                let mut options = vec![(None, servers::channel_no_category().to_owned())];
                options.extend(
                    detail
                        .categories
                        .iter()
                        .map(|x| (Some(x.id), x.name().to_owned())),
                );
                select(
                    ui,
                    select_id,
                    servers::channel_category_label(),
                    &options,
                    category,
                )
            });
            if detail.knows_warnings() {
                warning_field(ui, warning_id, &mut warning.value);
            }
            let mut submit = field.submitted;
            // A copy that is made another kind of channel has none of them.
            let mut voice_edit = voice_edit.filter(|_| voice);
            if let Some(edit) = voice_edit.as_deref_mut() {
                submit |= voice_settings(ui, quality_id, edit);
            }
            let before = (access.value.clone(), access.talk.clone());
            let mut to_roles = super::access::field(
                ui,
                access_id,
                List::See,
                List::See.hint(),
                &detail,
                roles_href.as_deref(),
                &mut access.value,
            );
            if access.value.is_some() {
                super::access::single_members(
                    ui,
                    app,
                    members_id,
                    &detail,
                    &mut access.value,
                    &mut access.member_query,
                );
            }
            super::access::seen_by_list(ui, app, access_id.with("seen"), &detail, &access.value);
            let list = List::talk(voice);
            to_roles |= super::access::field(
                ui,
                talk_id,
                list,
                list.hint(),
                &detail,
                roles_href.as_deref(),
                &mut access.talk,
            );
            if before != (access.value.clone(), access.talk.clone()) {
                *follow = false;
            }
            // The link to Rollen leaves the dialog, as a link on the web
            // leaves the page.
            if let Some(href) = roles_href.as_deref().filter(|_| to_roles) {
                app.nav.navigate(href);
                done = true;
            }
            buttons(ui, |ui| {
                submit |= ui
                    .add(
                        Button::new(if editing.is_some() {
                            gelabber_i18n::common::save()
                        } else {
                            servers::form_create()
                        })
                        .primary(),
                    )
                    .clicked();
                if ui
                    .add(Button::new(gelabber_i18n::common::cancel()).ghost())
                    .clicked()
                {
                    done = true;
                }
            });
            if submit {
                if let Some(edit) = voice_edit.as_deref_mut() {
                    edit.error = edit.value.user_limit().is_none();
                }
                let limit_refused = voice_edit.as_ref().is_some_and(|v| v.error);
                let tags_refused = forum && !tags.check();
                let topic_refused = Some(&shown_topic).filter(|t| t.code.is_some());
                match rules::validate_name(name) {
                    Some(code) => *error = Some(rules::field_message("name", code)),
                    None if limit_refused || tags_refused => {}
                    None if let Some(refused) = topic_refused => {
                        ui.memory_mut(|m| m.request_focus(refused.id));
                    }
                    None => {
                        let name = name.trim();
                        // A new channel sends both lists as shown, its
                        // category's unless edited (GEL-95).
                        let initial = |list| editing.map(|_| list);
                        let lists = super::access::request(
                            Edit {
                                initial: initial(&access.initial),
                                value: &access.value,
                            },
                            Edit {
                                initial: initial(&access.initial_talk),
                                value: &access.talk,
                            },
                            &detail,
                        );
                        let stored = if voice { name.to_owned() } else { slug(name) };
                        let renamed = stored != *initial_name;
                        let starter = detail
                            .channels
                            .iter()
                            .any(|c| Some(c.id) == editing && c.starter_key.is_some());
                        let topic = if topic.text.dirty() {
                            Some(shown_topic.wire)
                        } else {
                            // A copy takes its source's.
                            Some(topic.saved.clone())
                                .filter(|saved| editing.is_none() && !saved.is_empty())
                        };
                        let require_tag = tags.require_patch().filter(|_| forum);
                        let tag_changes = match forum {
                            true => tags.changes(),
                            false => ForumTagChanges::default(),
                        };
                        match editing {
                            Some(channel) => {
                                app.client.save_forum_tags(server, channel, tag_changes);
                                app.client.update_channel(
                                    server,
                                    channel,
                                    ChannelPatch {
                                        // The name shown for one a new server
                                        // starts with is not the stored one.
                                        name: (!starter || renamed).then(|| name.to_owned()),
                                        starter_key: (starter && renamed).then(String::new),
                                        category_id: Some(
                                            category.map(|c| c.to_string()).unwrap_or_default(),
                                        ),
                                        lists,
                                        user_limit: voice_edit
                                            .as_ref()
                                            .filter(|v| v.value.limit != v.initial.limit)
                                            .and_then(|v| v.value.user_limit()),
                                        audio_quality: voice_edit
                                            .as_ref()
                                            .filter(|v| v.value.quality != v.initial.quality)
                                            .map(|v| v.value.quality),
                                        topic,
                                        content_warning: (warning.value != warning.initial)
                                            .then(|| warning.value.map_or("", ContentWarning::code))
                                            .map(str::to_owned),
                                        require_tag,
                                    },
                                );
                            }
                            None => {
                                let settings = voice_edit.as_ref().map(|v| &v.value);
                                let new = NewChannel {
                                    name: name.to_owned(),
                                    kind: *kind,
                                    category: *category,
                                    lists,
                                    topic,
                                    content_warning: warning.value,
                                    user_limit: settings
                                        .and_then(VoiceSettings::user_limit)
                                        .filter(|limit| *limit > 0),
                                    audio_quality: settings
                                        .map_or(AudioQuality::Standard, |v| v.quality),
                                    require_tag: forum && tags.require,
                                    tags: tag_changes,
                                };
                                new_channel::create(ui.ctx(), app, server, new);
                            }
                        }
                        done = true;
                    }
                }
            }
            if let Some(webhooks) = webhooks.as_deref_mut() {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    webhooks.channel_section(ui, app, &detail);
                });
            }
        },
        None,
    );
    if let Some(webhooks) = webhooks {
        webhooks.dialogs(&ctx, app, &detail);
        controls::show_confirm(&ctx);
    }
    !(output.close_requested || done)
}

/// "Thema" (GEL-186), a forum's "Leitfaden" (GEL-272). It can name anyone
/// and anything of the server, as nobody is notified.
fn topic_field(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    topic: &mut TopicEdit,
    forum: bool,
) -> message_text::Shown {
    let look = message_text::Look {
        id: Id::unique("channel-topic"),
        field: "topic",
        label: match forum {
            true => forums::guideline(),
            false => servers::channel_topic_label(),
        },
        hint: match forum {
            true => forums::guideline_hint(),
            false => servers::channel_topic_hint(),
        },
        max: 1024,
        // `.lr-message-edit`: 4 above it, and 3.5em high at least.
        gap: 6.0 + 4.0,
        min_height: 50.75,
        list_below: true,
    };
    let (me, members) = app.client.with_state(|s| {
        let me = s.me().map(|m| m.id).unwrap_or_default();
        let members = mentions::server_members(detail);
        (me, Member::with_nicknames(members, s))
    });
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let saved = &topic.saved;
        topic
            .text
            .show(ui, app.images, &look, me, &members, saved, None)
    })
    .inner
}

/// "Inhaltswarnung" (GEL-264), with what it does under it.
fn warning_field(ui: &mut Ui, id: Id, value: &mut Option<ContentWarning>) {
    let c = Theme::of(ui.ctx()).c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let label = servers::channel_warning_label();
        text::label(ui, label, text::UI, c.text);
        let marks = [ContentWarning::Spoiler, ContentWarning::Adult];
        let options: Vec<_> = std::iter::once((None, servers::channel_warning_none().to_owned()))
            .chain(marks.map(|w| (Some(w), content_notice::label(w).to_owned())))
            .collect();
        let select = select(ui, id, label, &options, value);
        let hint = servers::channel_warning_hint();
        ui.ctx()
            .accesskit_node_builder(select.id, |node| node.set_description(hint));
        let hint = Block::wrapped(ui, hint, text::META, c.muted, ui.available_width());
        text::show(ui, &hint);
    });
}

fn kind_words(kind: ChannelKind) -> (&'static str, &'static str) {
    match kind {
        ChannelKind::Voice => (
            servers::channel_kind_voice(),
            servers::channel_kind_voice_hint(),
        ),
        ChannelKind::Forum => (forums::kind(), forums::kind_hint()),
        ChannelKind::Media => (forums::kind_media(), forums::kind_media_hint()),
        _ => (
            servers::channel_kind_text(),
            servers::channel_kind_text_hint(),
        ),
    }
}

/// Two choices of "Kanalart" side by side, as high as the longer hint asks.
fn kind_cards(ui: &mut Ui, kinds: [ChannelKind; 2], chosen: &mut ChannelKind) {
    let c = Theme::of(ui.ctx()).c;
    let width = (ui.available_width() - 8.0) / 2.0;
    let hints = kinds.map(|kind| {
        let room = width - 46.0 - 13.0;
        Block::wrapped(ui, kind_words(kind).1, text::META, c.muted, room)
    });
    let lines = hints[0].height().max(hints[1].height());
    let size = Vec2::new(width, 63.0 + lines - text::META.line_px());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (kind, hint) in kinds.into_iter().zip(&hints) {
            kind_card(ui, size, kind, hint, chosen);
        }
    });
}

/// A `RadioCard`: the radio, then the label and its hint.
fn kind_card(ui: &mut Ui, size: Vec2, kind: ChannelKind, hint: &Block, chosen: &mut ChannelKind) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = kind_words(kind).0;
    let on = *chosen == kind;
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
    let fill = if on {
        c.selected
    } else if response.hovered() {
        c.hover
    } else {
        c.panel
    };
    let border = Stroke::new(1.0, if on { c.accent } else { c.border_strong });
    ui.painter().rect(
        rect,
        corner(theme.radius.md),
        fill,
        border,
        StrokeKind::Inside,
    );
    controls::radio_mark(ui, pos2(rect.left() + 13.0, rect.top() + 12.0), on);
    let x = rect.left() + 46.0;
    icons::paint(
        ui.painter(),
        common::channel_icon(kind),
        pos2(x, rect.top() + 16.0),
        14.0,
        c.text,
    );
    let strong = Block::single(ui, label, text::UI.weight(600.0), c.text);
    strong.paint(ui.painter(), pos2(x + 14.0 + 6.0, rect.top() + 13.0));
    hint.paint(
        ui.painter(),
        pos2(x, rect.top() + 13.0 + strong.height() + 3.0),
    );
    if response.clicked() {
        *chosen = kind;
    }
}

/// "Benutzerlimit" and "Audioqualität" of a voice channel (GEL-158), with
/// what the quality costs under it. Whether Enter in the limit submits.
fn voice_settings(ui: &mut Ui, quality_id: Id, edit: &mut VoiceEdit) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let limit = TextField::new("channel-user-limit", &mut edit.value.limit)
        .label(servers::channel_user_limit_label())
        .placeholder(servers::channel_user_limit_none())
        .hint(Some(servers::channel_user_limit_hint()))
        .error(edit.error.then(servers::channel_user_limit_invalid))
        .show(ui);
    if limit.response.changed() {
        edit.error = false;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let label = servers::channel_quality_label();
        text::label(ui, label, text::UI, c.text);
        let options = [
            (AudioQuality::Standard, servers::channel_quality_standard()),
            (AudioQuality::High, servers::channel_quality_high()),
            (AudioQuality::Music, servers::channel_quality_music()),
        ]
        .map(|(quality, name)| (quality, name.to_owned()));
        let select = select(ui, quality_id, label, &options, &mut edit.value.quality);
        let hint = match edit.value.quality {
            AudioQuality::Standard => servers::channel_quality_hint_standard(),
            AudioQuality::High => servers::channel_quality_hint_high(),
            AudioQuality::Music => servers::channel_quality_hint_music(),
        };
        ui.ctx()
            .accesskit_node_builder(select.id, |node| node.set_description(hint));
        let hint = Block::wrapped(ui, hint, text::META, c.muted, ui.available_width());
        text::show(ui, &hint);
    });
    limit.submitted
}

/// The category dialog's fields: the name, "Zugriff" and "Schreiben und
/// Sprechen" (GEL-95), what they opened with, and "Auch auf {n} Kanäle
/// übertragen".
struct CategoryForm<'a> {
    name: &'a mut String,
    error: &'a mut Option<String>,
    access: &'a mut Selection,
    talk: &'a mut Selection,
    initial_name: &'a str,
    initial_access: &'a Selection,
    initial_talk: &'a Selection,
    apply: &'a mut bool,
}

fn category_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    editing: Option<Uuid>,
    form: CategoryForm,
) -> bool {
    let ctx = ui.ctx().clone();
    let title = if editing.is_some() {
        servers::category_edit_title()
    } else {
        servers::category_create_title()
    };
    let access_id = Id::unique(("category-access", server));
    let talk_id = Id::unique(("category-talk", server));
    for list in [access_id, talk_id] {
        if ctx.data(|d| d.get_temp::<bool>(list)).unwrap_or(false)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            ctx.data_mut(|d| d.insert_temp(list, false));
        }
    }
    // A server left meanwhile takes its dialog along.
    let Some(detail) = app.client.with_state(|s| s.detail(server).cloned()) else {
        return false;
    };
    let mut done = false;
    let output = Modal::new(("category-dialog", server), title).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            let field = TextField::new("category-name", form.name)
                .label(servers::form_name_label())
                .autofocus(true)
                .char_limit(100)
                .error(form.error.as_deref())
                .show(ui);
            if field.response.changed() {
                *form.error = None;
            }
            // A category's lists have "Nur Inhaber" but no single members
            // and no "Sehen den Kanal" (GEL-99).
            let hint = servers::category_access_hint();
            super::access::field(ui, access_id, List::See, hint, &detail, None, form.access);
            let talk = List::Talk;
            super::access::field(ui, talk_id, talk, talk.hint(), &detail, None, form.talk);
            // The channels the lists would change, offered only on edit.
            let differing: Vec<(Uuid, String)> = match editing {
                Some(id) => super::access::differing(&detail, id, form.access, form.talk)
                    .into_iter()
                    .map(|ch| (ch.id, common::channel_tag(ch.kind, ch.name())))
                    .collect(),
                _ => Vec::new(),
            };
            if !differing.is_empty() {
                apply_offer(ui, form.apply, &differing);
            }
            let mut submit = field.submitted;
            buttons(ui, |ui| {
                submit |= ui
                    .add(
                        Button::new(if editing.is_some() {
                            gelabber_i18n::common::save()
                        } else {
                            servers::form_create()
                        })
                        .primary(),
                    )
                    .clicked();
                if ui
                    .add(Button::new(gelabber_i18n::common::cancel()).ghost())
                    .clicked()
                {
                    done = true;
                }
            });
            if submit {
                match rules::validate_name(form.name) {
                    Some(code) => *form.error = Some(rules::field_message("name", code)),
                    None => {
                        let name = form.name.trim();
                        // A list goes when it changed, with its flag; a new
                        // category's when it is not everyone (GEL-99).
                        let lists = super::access::category_request(
                            Edit {
                                initial: Some(form.initial_access),
                                value: form.access,
                            },
                            Edit {
                                initial: Some(form.initial_talk),
                                value: form.talk,
                            },
                            &detail,
                        );
                        match editing {
                            Some(id) => {
                                let renamed = name != form.initial_name;
                                let starter = detail
                                    .categories
                                    .iter()
                                    .any(|c| c.id == id && c.starter_key.is_some());
                                let patch = CategoryPatch {
                                    name: renamed.then(|| name.to_owned()),
                                    starter_key: (starter && renamed).then(String::new),
                                    ..lists
                                };
                                let apply: Vec<Uuid> = if *form.apply {
                                    differing.iter().map(|(id, _)| *id).collect()
                                } else {
                                    Vec::new()
                                };
                                let patch = (patch != CategoryPatch::default()).then_some(patch);
                                if patch.is_some() || !apply.is_empty() {
                                    app.client.update_category(server, id, patch, apply);
                                }
                            }
                            None => app.client.create_category(
                                server,
                                CategoryPatch {
                                    name: Some(name.to_owned()),
                                    ..lists
                                },
                            ),
                        }
                        done = true;
                    }
                }
            }
        },
        None,
    );
    !(output.close_requested || done)
}

/// "Auch auf {n} Kanäle übertragen" (GEL-95): a checkbox, and under it the
/// names of the channels it applies to.
fn apply_offer(ui: &mut Ui, apply: &mut bool, channels: &[(Uuid, String)]) {
    let c = Theme::of(ui.ctx()).c;
    let label = servers::category_apply(channels.len() as u64);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let width = ui.available_width();
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, 21.0), egui::Sense::hover());
        let check = Rect::from_min_size(pos2(row.left(), row.center().y - 10.0), Vec2::splat(20.0));
        ui.put(check, crate::widgets::Checkbox::new(apply).label(&label));
        let block = Block::single(ui, &label, text::UI, c.text);
        block.paint(ui.painter(), pos2(row.left() + 28.0, row.top()));
        let hit = ui.interact(
            Rect::from_min_size(
                row.min + Vec2::new(28.0, 0.0),
                Vec2::new(block.width(), 21.0),
            ),
            Id::unique("category-apply-label"),
            egui::Sense::click(),
        );
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit.clicked() {
            *apply = !*apply;
        }
        // The names line up with the label.
        ui.horizontal(|ui| {
            ui.add_space(28.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (_, name) in channels {
                    let shown = text::label(ui, name, text::META, c.muted);
                    shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
                }
            });
        });
    });
}

/// "Neue Nachricht" (`NewMessageDialog`): anyone from the servers you
/// share. The keyboard or a click checks a person, up to nine friends
/// (GEL-311), and the footer's button writes to one or creates the group.
fn new_message(ui: &mut Ui, app: &mut AppCtx, form: &mut NewMessage) -> bool {
    let NewMessage {
        picker,
        waiting,
        loaded,
        to,
        pick,
        name: group_name,
        creating,
        asked,
    } = form;
    let ctx = ui.ctx().clone();
    if *creating {
        if let Some(group) = app.client.take_created_group() {
            app.nav.navigate(&format!("/d/{group}"));
            return false;
        }
        let state = app.client.with_state(|s| s.op("group_create").cloned());
        if !matches!(state, Some(OpState::Pending)) {
            *creating = false;
        }
    }
    if let Some(user) = *waiting {
        if let Some(dm) = app.client.with_state(|s| s.dm_with(user).map(|d| d.id)) {
            app.nav.navigate(&format!("/d/{dm}"));
            return false;
        }
        if matches!(
            app.client.with_state(|s| s.op("dm").cloned()),
            Some(OpState::Failed(_))
        ) {
            *waiting = None;
        }
    }
    let (people, missing) = app.client.with_state(|s| {
        let missing: Vec<Uuid> = s
            .servers
            .iter()
            .filter(|v| s.detail(v.id).is_none())
            .map(|v| v.id)
            .collect();
        // id, name, avatar, detail, note, friend.
        type Shown = (Uuid, String, Option<String>, String, Option<String>, bool);
        let rows: Vec<Shown> = super::people::candidates(s)
            .into_iter()
            .map(|person| {
                let (detail, note) = if person.dm.is_some() {
                    (dms::new_message_continue().to_owned(), None)
                } else if person.friend {
                    (
                        gelabber_i18n::friends::new_message_friend().to_owned(),
                        None,
                    )
                } else {
                    // The rule on a line of its own: with the servers it
                    // would not fit.
                    (
                        gelabber_i18n::friends::new_message_request(&person.servers.join(", ")),
                        Some(gelabber_i18n::friends::new_message_request_rule(
                            gelabber_client::REQUEST_MESSAGE_LIMIT,
                        )),
                    )
                };
                let Candidate {
                    id,
                    name,
                    avatar,
                    friend,
                    ..
                } = person;
                (id, name, avatar, detail, note, friend)
            })
            .collect();
        (rows, missing)
    });
    if !*loaded {
        for id in &missing {
            app.client.refresh_server(*id);
        }
        *loaded = true;
    }
    let write = |app: &mut AppCtx, waiting: &mut Option<Uuid>, user: Uuid| {
        let dm = app.client.with_state(|s| s.dm_with(user).map(|d| d.id));
        match dm {
            Some(dm) => app.nav.navigate(&format!("/d/{dm}")),
            None => {
                app.client.start_dm(user);
                *waiting = Some(user);
            }
        }
        dm.is_some()
    };
    // Not before everyone is known: a second person may have the name.
    let known = missing.is_empty()
        && app.client.with_state(|s| {
            let no_friends = matches!(s.op("friends"), Some(OpState::Failed(_)));
            s.dms_loaded && (s.friends.is_some() || no_friends)
        });
    if known
        && let Some(name) = to.take()
        && name == picker.query
    {
        let wanted = name.to_lowercase();
        let mut named = people.iter().filter(|p| p.1.to_lowercase() == wanted);
        if let (Some(person), None) = (named.next(), named.next())
            && write(app, waiting, person.0)
        {
            return false;
        }
    }
    // filterCandidates: best match first, the list order among equals.
    let mut scored: Vec<(u8, usize)> = people
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            super::overlays::picker::match_score(&picker.query, &p.1).map(|s| (s, i))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let shown: Vec<_> = scored.iter().map(|(_, i)| &people[*i]).collect();
    let rows: Vec<Row> = shown
        .iter()
        .map(|(id, name, avatar, detail, note, friend)| Row {
            label: name.clone(),
            detail: Some(detail.clone()),
            note: note.clone(),
            trailing: None,
            icon: RowIcon::Avatar {
                id: Some(*id),
                name: name.clone(),
                url: avatar.clone(),
                presence: None,
            },
            badge: gelabber_client::Badge::default(),
            checked: Some(pick.is_chosen(*id)),
            disabled: !pick.allows(*id, *friend),
        })
        .collect();
    let nobody = missing.is_empty() && people.is_empty();
    let empty = if !missing.is_empty() {
        gelabber_i18n::common::loading().to_owned()
    } else if nobody {
        dms::new_message_nobody().to_owned()
    } else {
        dms::new_message_not_found(picker.query.trim())
    };
    // With nobody to write to, the ways to someone (GEL-261).
    let discover = nobody && crate::screens::discover::enabled(&ctx, app) == Some(true);
    let mut picked = None;
    let mut way = None;
    let busy = waiting.is_some() || *creating;
    let outcome = pick.outcome();
    let chosen: Vec<&str> = pick
        .chosen()
        .filter_map(|id| people.iter().find(|p| p.0 == id).map(|p| p.1.as_str()))
        .collect();
    let refused = app.client.with_state(|s| match s.op("group_create") {
        Some(OpState::Failed(e)) if *asked && !*creating => Some(e.said().to_owned()),
        _ => None,
    });
    let mut go = false;
    let mut footer = |ui: &mut Ui| {
        let (label, ready) = match &outcome {
            super::groups::Outcome::Group(_) => (dms::group_create(), true),
            super::groups::Outcome::Dm(_) => (dms::new_message_write(), true),
            super::groups::Outcome::Nothing => (dms::new_message_write(), false),
        };
        let button = Button::new(label)
            .primary()
            .disabled(!ready)
            .pending(busy.then_some(label));
        go |= ui.add(button).clicked() && ready && !busy;
    };
    let output = Modal::new("new-message", dms::new_message()).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            picked = super::overlays::picker::show(
                ui,
                app.images,
                "new-message-query",
                picker,
                dms::new_message_people(),
                dms::new_message_placeholder(),
                &rows,
                &empty,
                busy,
            );
            if nobody {
                way = nobody_actions(ui, discover);
            }
            if !nobody {
                let c = Theme::of(ui.ctx()).c;
                ui.add_space(8.0);
                let hint = if pick.full() {
                    dms::new_message_limit().to_owned()
                } else if chosen.is_empty() {
                    dms::new_message_group_hint().to_owned()
                } else {
                    gelabber_i18n::intl::and_list(&chosen)
                };
                text::label(ui, &hint, text::META, c.muted);
            }
            if matches!(outcome, super::groups::Outcome::Group(_)) {
                ui.add_space(12.0);
                TextField::new("new-group-name", group_name)
                    .label(dms::group_name())
                    .placeholder(dms::group_name_placeholder())
                    .char_limit(gelabber_client::GROUP_NAME_MAX)
                    .error(refused.as_deref())
                    .show(ui);
            }
        },
        Some(&mut footer),
    );
    match way {
        Some(Way::FriendCode) => {
            super::friends::open_add(&ctx, app.nav);
            return false;
        }
        Some(Way::Discover) => {
            app.nav
                .navigate(&crate::route::Route::Discover(Default::default()).path());
            return false;
        }
        None => {}
    }
    if let Some(i) = picked {
        pick.toggle(shown[i].0, shown[i].5);
    }
    if go {
        match outcome {
            super::groups::Outcome::Dm(user) => {
                if write(app, waiting, user) {
                    return false;
                }
            }
            super::groups::Outcome::Group(users) => {
                app.client.create_group(users, group_name.clone());
                *creating = true;
                *asked = true;
            }
            super::groups::Outcome::Nothing => {}
        }
    }
    !output.close_requested
}

/// Where the new-message dialog sends someone who has nobody to write to.
enum Way {
    FriendCode,
    Discover,
}

/// Under the picker's "Keine Personen." (outside its status line):
/// "Freundescode eingeben", and "Server entdecken" while the directory is
/// on; centred in a row 8 apart.
fn nobody_actions(ui: &mut Ui, discover: bool) -> Option<Way> {
    let mut buttons = vec![(Way::FriendCode, Button::new(dms::new_message_friend_code()))];
    if discover {
        buttons.push((Way::Discover, Button::new(dms::new_message_discover())));
    }
    let widths: Vec<f32> = buttons.iter().map(|(_, b)| b.natural_width(ui)).collect();
    let row_w = widths.iter().sum::<f32>() + 8.0 * (widths.len() - 1) as f32;
    let (row, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), egui::Sense::hover());
    let mut left = row.center().x - row_w / 2.0;
    let mut way = None;
    for ((value, button), w) in buttons.into_iter().zip(widths) {
        let at = Rect::from_min_size(pos2(left, row.top()), Vec2::new(w, 36.0));
        if ui.put(at, button).clicked() {
            way = Some(value);
        }
        left += w + 8.0;
    }
    way
}

/// `Select` (components/ui/Select.tsx): a `.ui-field` box with the chosen
/// name and a 14px chevron 11px from the right; a click lists the options.
fn select<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: Id,
    name: &str,
    options: &[(T, String)],
    value: &mut T,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 37.0), egui::Sense::click());
    // The `<label for>` of the web's select.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name));
    let rect = crate::widgets::snap(ui.ctx(), rect);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        open = !open;
    }
    let painter = ui.painter();
    if open {
        crate::widgets::focus_ring(painter, rect, theme.radius.sm, &theme);
    }
    painter.rect(
        rect,
        corner(theme.radius.sm),
        c.bg,
        Stroke::new(1.0, if open { c.focus } else { c.border_strong }),
        StrokeKind::Inside,
    );
    let label = options
        .iter()
        .find(|(v, _)| v == value)
        .or(options.first())
        .map_or("", |(_, l)| l.as_str());
    let block = line(ui, label, text::BODY, c.text, rect.width() - 12.0 - 34.0);
    paint_mid(painter, &block, rect.left() + 12.0, rect.center().y);
    icons::paint(
        painter,
        Icon::Chevron,
        pos2(rect.right() - 11.0 - 14.0, rect.center().y - 7.0),
        14.0,
        c.muted,
    );
    if open {
        // The popover tops out at 360 like `.ui-popover`.
        let picked = crate::widgets::Popover::new(id, rect)
            .min_width(rect.width().min(360.0))
            .select_list()
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut picked = None;
                for (v, l) in options {
                    if crate::widgets::menu_item(ui, None, l, false).clicked() {
                        picked = Some(*v);
                    }
                }
                picked
            });
        match picked {
            // A press outside; the box itself toggles above.
            None => open = false,
            Some(Some(v)) => {
                *value = v;
                open = false;
            }
            Some(None) => {}
        }
    }
    ui.data_mut(|d| d.insert_temp(id, open));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::{click, click_role};

    #[test]
    fn invites_parse_like_the_web() {
        let own = "http://127.0.0.1:5180/invite/x";
        let invite = Linked::Invite("abcdefghjkmn".into());
        assert_eq!(parse_invite("abcdefghjkmn", own), Ok(invite.clone()));
        assert_eq!(parse_invite("ABCDEFGHJKMN", own), Ok(invite.clone()));
        assert_eq!(
            parse_invite("/invite/abcdefghjkmn", own),
            Ok(invite.clone())
        );
        assert_eq!(
            parse_invite("http://127.0.0.1:5180/invite/abcdefghjkmn", own),
            Ok(invite.clone())
        );
        assert_eq!(
            parse_invite("https://example.org/invite/abcdefghjkmn", own),
            Err(InviteError::Foreign(Some(ForeignInvite {
                host: "example.org".into(),
                url: "https://example.org/invite/abcdefghjkmn".into(),
            })))
        );
        for input in [
            "/template/ABCDEFGHJKMN",
            "http://127.0.0.1:5180/template/abcdefghjkmn/",
        ] {
            let template = Linked::Template("abcdefghjkmn".into());
            assert_eq!(parse_invite(input, own), Ok(template), "{input}");
        }
        assert_eq!(parse_invite("  ", own), Err(InviteError::Empty));
        for input in ["hallo", "/invite/%", "http://127.0.0.1:5180/s/abcdefghjkmn"] {
            assert_eq!(parse_invite(input, own), Err(InviteError::Invalid));
        }
    }

    /// Only scheme, host and code of a link to another instance are kept,
    /// and only for `http(s)://<host>/invite/<code>` and
    /// `…/template/<code>`.
    #[test]
    fn a_foreign_invite_says_where_it_leads() {
        let own = "https://gelabber.example/invite/x";
        let foreign = |input: &str| match parse_invite(input, own) {
            Err(InviteError::Foreign(invite)) => invite,
            other => panic!("{input}: {other:?}"),
        };
        assert_eq!(
            foreign("http://gelabber.example@other.example:8080/invite/ABCDEFGHJKMN/?next=x#y"),
            Some(ForeignInvite {
                host: "other.example:8080".into(),
                url: "http://other.example:8080/invite/abcdefghjkmn".into(),
            })
        );
        let template = "https://other.example/template/abcdefghjkmn";
        assert_eq!(foreign(template).unwrap().url, template);
        // A Cyrillic "е": the name that looks alike shows as what it is.
        let alike = foreign("https://gelabb\u{435}r.example/invite/abcdefghjkmn");
        assert_eq!(alike.unwrap().host, "xn--gelabbr-dhg.example");
        // Cut at the end, it would pass for this instance.
        let long = format!("gelabber.example.{}.other.example", "a".repeat(30));
        let url = format!("https://{long}/invite/abcdefghjkmn");
        assert_eq!(
            foreign(&url),
            Some(ForeignInvite {
                host: format!("…{}.other.example", "a".repeat(17)),
                url,
            })
        );
        for input in [
            "other.example/invite/abcdefghjkmn",
            "https://other.example/invite/kurz",
            "https://other.example/s/abcdefghjkmn",
            "https://other.example/app/invite/abcdefghjkmn",
            "https://other.example/",
        ] {
            assert_eq!(foreign(input), None, "{input}");
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Mein  Kanal_neu"), "mein-kanal-neu");
        assert_eq!(slug("#spiele"), "spiele");
    }

    fn invite(code: &str) -> Invite {
        serde_json::from_value(serde_json::json!({
            "code": code, "server_id": Uuid::nil(), "created_by": Uuid::nil(),
            "created_at": "2026-01-01T00:00:00Z", "expires_at": null,
            "max_uses": null, "uses": 0,
            "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
        }))
        .expect("invite")
    }

    /// Chips by index, no roles.
    fn terms(expiry: usize, uses: usize) -> Terms {
        Terms {
            expiry,
            uses,
            ..Terms::default()
        }
    }

    /// InviteDialog: a failed change puts the chips back to the link shown,
    /// whose terms the summary and "Link kopieren" name.
    #[test]
    fn a_failed_terms_change_keeps_the_terms_of_the_link_shown() {
        let mut s = InviteState::new(Uuid::nil(), "Wohnzimmer");
        s.invite = Some((invite("aaaaaaaaaaaa"), Terms::default()));
        s.own = Some(Vec::new());
        s.made = true;
        let hour = terms(0, 0);
        s.terms = hour.clone();
        let failed = ApiError::network(gelabber_client::NetworkFault::Interrupted, "offline");
        assert_eq!(settle(&mut s, hour.clone(), Err(failed)), None);
        assert_eq!(s.terms, Terms::default());
        assert_eq!(shown_terms(&s), &Terms::default());
        assert!(s.error.is_some());
        // The retry of the same chip works and replaces the unseen link.
        s.terms = hour.clone();
        assert_eq!(
            settle(&mut s, hour.clone(), Ok(invite("bbbbbbbbbbbb"))),
            Some("aaaaaaaaaaaa".into())
        );
        assert_eq!(shown_terms(&s), &hour);
        assert!(s.error.is_none());
        // A copied link stays valid.
        s.handed_out = true;
        assert_eq!(
            settle(&mut s, Terms::default(), Ok(invite("cccccccccccc"))),
            None
        );
    }

    /// Chips changed while the own links are still asked for make no link,
    /// and chips set back to the link on screen keep it.
    #[test]
    fn a_terms_change_waits_for_the_own_links_and_keeps_a_link_that_fits() {
        let hour = terms(0, 0);
        let mut s = InviteState::new(Uuid::nil(), "Wohnzimmer");
        s.terms = hour.clone();
        assert_eq!(retarget(&s), Retarget::Wait);
        s.own = Some(Vec::new());
        assert_eq!(retarget(&s), Retarget::Want);
        s.invite = Some((invite("aaaaaaaaaaaa"), hour));
        assert_eq!(retarget(&s), Retarget::Keep);
        s.terms = Terms::default();
        assert_eq!(retarget(&s), Retarget::Want);
    }

    /// A link made for terms that changed again meanwhile is revoked: the
    /// dialog never showed it (InviteDialog's `latest`).
    #[test]
    fn a_superseded_link_is_revoked() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("invite-superseded");
        let release = Arc::new(AtomicBool::new(false));
        let served = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (hold, count) = (release.clone(), served.clone());
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "POST" && path == format!("/servers/{HOME}/invites") {
                let code = if body.contains("\"expires_in_hours\":1}") {
                    while !hold.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    "einestunde22"
                } else if body.contains("\"expires_in_hours\":24}") {
                    "vierundzwanz"
                } else {
                    "siebentage22"
                };
                count.fetch_add(1, Ordering::SeqCst);
                return Some(Reply::json(serde_json::json!({
                    "code": code, "server_id": HOME, "created_by": HOME,
                    "created_at": "2026-01-01T00:00:00Z", "expires_at": null,
                    "max_uses": null, "uses": 0,
                    "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
                })));
            }
            if method == "DELETE" && path.starts_with("/invites/") {
                return Some(Reply::json(serde_json::Value::Null));
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        crate::app::testkit::wait_for_label(&mut harness, "allgemein");
        open_invite(
            &harness.ctx.clone(),
            HOME.parse().expect("id"),
            "Wohnzimmer",
        );
        let posts = || {
            let post = format!("POST /servers/{HOME}/invites");
            api.seen.lock().iter().filter(|r| **r == post).count()
        };
        let served_now = || served.load(Ordering::SeqCst);
        wait_for(&mut harness, "the first link", |_| served_now() == 1);
        harness.run_steps(3);
        click(&mut harness, "Link-Optionen ändern");
        crate::app::testkit::wait_for_label(&mut harness, "1 Stunde");
        click(&mut harness, "1 Stunde");
        wait_for(&mut harness, "the held request", |_| posts() == 2);
        crate::app::testkit::click_now(&mut harness, "24 Stunden", |h| {
            use egui_kittest::kittest::Queryable;
            h.query_by_label("24 Stunden")
                .map(crate::app::testkit::id_of)
        });
        wait_for(&mut harness, "the newest link", |_| served_now() == 2);
        harness.run_steps(5);
        release.store(true, Ordering::SeqCst);
        wait_for(&mut harness, "the unseen link's revoke", |_| {
            api.saw("DELETE /invites/einestunde22")
        });
        // The link replaced by the shown one goes too (its own request, in
        // either order); the shown one stays.
        wait_for(&mut harness, "the replaced link's revoke", |_| {
            api.saw("DELETE /invites/siebentage22")
        });
        crate::app::testkit::wait_until_idle(&mut harness);
        assert!(!api.saw("DELETE /invites/vierundzwanz"));
    }

    /// A link with these times and limit, as the API sends it.
    fn link(code: &str, created: &str, expires: Option<&str>, max_uses: Option<i32>) -> Invite {
        serde_json::from_value(serde_json::json!({
            "code": code, "server_id": Uuid::nil(), "created_by": Uuid::nil(),
            "created_at": created, "expires_at": expires,
            "max_uses": max_uses, "uses": 0,
            "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
        }))
        .expect("invite")
    }

    /// inviteTerms.ts `termsOf`, `ownLink`: the lifetime in whole hours
    /// (the API's clock and the database's differ by milliseconds), the
    /// newest link with the chips' terms.
    #[test]
    fn lifetimes_and_own_links() {
        let week = link(
            "aaaaaaaaaaaa",
            "2026-12-01T10:00:00Z",
            Some("2026-12-08T10:00:00.412Z"),
            None,
        );
        assert_eq!(lifetime_hours(&week), Some(168));
        let never = link("bbbbbbbbbbbb", "2026-12-01T10:00:00Z", None, None);
        assert_eq!(lifetime_hours(&never), None);

        let day = link(
            "cccccccccccc",
            "2026-12-01T12:00:00Z",
            Some("2026-12-02T12:00:00Z"),
            None,
        );
        let week_new = link(
            "dddddddddddd",
            "2026-12-01T11:00:00Z",
            Some("2026-12-08T11:00:00Z"),
            None,
        );
        let own = [day, week_new.clone(), week];
        assert_eq!(own_link(&own, &Terms::default()), Some(&week_new));
        // GEL-127: a link with roles is not the ordinary one, nor one with
        // other roles.
        let [one, two] = [1, 2].map(Uuid::from_u128);
        let giving = |roles: &[Uuid]| Terms {
            roles: roles.iter().copied().collect(),
            ..Terms::default()
        };
        let mut both = week_new.clone();
        both.role_ids = vec![two, one];
        let both = [both];
        assert_eq!(own_link(&both, &giving(&[])), None);
        assert_eq!(own_link(&both, &giving(&[one])), None);
        assert_eq!(own_link(&both, &giving(&[one, two])), Some(&both[0]));
        let limited = own.map(|mut i| {
            i.max_uses = Some(5);
            i
        });
        assert_eq!(own_link(&limited, &Terms::default()), None);
    }

    #[test]
    fn leaving_names_only_a_link_made_here_and_not_copied() {
        let mut s = InviteState::new(Uuid::nil(), "Wohnzimmer");
        s.invite = Some((invite("aaaaaaaaaaaa"), Terms::default()));
        s.made = true;
        let before = s.latest.load(Ordering::SeqCst);
        assert_eq!(s.leave(), Some("aaaaaaaaaaaa".into()));
        assert_eq!(s.latest.load(Ordering::SeqCst), before + 1);
        s.handed_out = true;
        assert_eq!(s.leave(), None);
        s.handed_out = false;
        s.made = false;
        assert_eq!(s.leave(), None);
    }

    /// The app on `/d` with "Neue Nachricht" open and nobody to write to,
    /// the server directory on or off.
    fn nobody_to_write_to(
        api: &crate::app::testkit::FakeApi,
    ) -> egui_kittest::Harness<'static, crate::Launcher> {
        use crate::app::testkit::{launcher, wait_until_idle};

        let mut h = launcher(api, "/d");
        wait_until_idle(&mut h);
        open_new_message(&h.ctx.clone());
        wait_until_idle(&mut h);
        h
    }

    fn directory(on: bool) -> crate::app::testkit::FakeApi {
        use crate::app::testkit::{FakeApi, Reply};

        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/directory") => Some(Reply::json(
                serde_json::json!({"enabled": on, "languages": [], "topics": []}),
            )),
            _ => None,
        })
    }

    /// GEL-261: with nobody to write to, "Freundescode eingeben" closes the
    /// dialog for the friends page on "Hinzufügen"; "Server entdecken"
    /// only while the directory is on.
    #[test]
    fn with_nobody_to_write_to_the_dialog_offers_a_friend_code() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{wait_for_label, wait_for_path};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("new-message-nobody");
        let api = directory(false);
        let mut h = nobody_to_write_to(&api);
        assert!(
            h.query_by_role_and_label(Role::Status, dms::new_message_nobody())
                .is_some()
        );
        assert!(h.query_by_label("Server entdecken").is_none());
        click(&mut h, "Freundescode eingeben");
        wait_for_path(&mut h, "/d/friends");
        wait_for_label(&mut h, "Anfrage senden");
        assert!(
            h.query_by_role_and_label(Role::Heading, "Neue Nachricht")
                .is_none(),
            "closed"
        );
    }

    #[test]
    fn with_nobody_to_write_to_the_dialog_offers_the_directory() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{wait_for_path, wait_until_idle};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("new-message-discover");
        let api = directory(true);
        let mut h = nobody_to_write_to(&api);
        click(&mut h, "Server entdecken");
        wait_for_path(&mut h, "/discover");
        wait_until_idle(&mut h);
        assert!(
            h.query_by_role_and_label(Role::Heading, "Neue Nachricht")
                .is_none(),
            "closed"
        );
    }

    /// GEL-85: "/msg" in a channel opens the DM of the one person of that
    /// name; two of a name are asked for in "Neue Nachricht".
    #[test]
    fn the_msg_command_opens_the_conversation_or_asks_who_is_meant() {
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_for_path, wait_until_idle, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        const DM: &str = "00000000-0000-4000-8000-0000000000d9";
        let _config = TempConfig::new("msg-command");
        let api = FakeApi::start(true, |method, path, _| {
            let person = |n: u8, name: &str| {
                serde_json::json!({
                    "user_id": format!("00000000-0000-4000-8000-00000000007{n}"),
                    "name": name, "username": name.to_lowercase(), "deactivated": false,
                    "avatar_url": null,
                    "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                    "accent_color": null, "avatar_decoration": null, "role": "member",
                    "role_ids": []
                })
            };
            if (method, path) == ("POST", "/dms") || path == format!("/dms/{DM}") {
                return Some(Reply::json(serde_json::json!({
                    "id": DM, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                    "peer": {"id": "00000000-0000-4000-8000-000000000071",
                             "name": "Jonas", "avatar_url": null}
                })));
            }
            let mut reply = workspace(method, path)?;
            for server in [&mut reply.body]
                .into_iter()
                .filter(|_| path.starts_with("/servers"))
                .flat_map(|body| match body {
                    serde_json::Value::Array(list) => list.iter_mut().collect(),
                    one => vec![one],
                })
            {
                server["permissions"] = serde_json::json!(["view_channels", "send_messages"]);
                if let Some(members) = server["members"].as_array_mut() {
                    members.extend([person(1, "Jonas"), person(2, "Mia"), person(3, "Mia")]);
                }
            }
            Some(reply)
        });
        let channel = format!("/s/{HOME}/c/{ALLGEMEIN}");
        let mut h = launcher(&api, &channel);
        wait_until_idle(&mut h);
        let run = |h: &mut egui_kittest::Harness<'static, crate::Launcher>, text: &str| {
            h.event(egui::Event::Text(text.into()));
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            wait_until_idle(h);
        };
        run(&mut h, "/msg Mia");
        assert!(h.query_by_label("Neue Nachricht").is_some());
        assert!(h.query_all_by_value("Mia").next().is_some());
        h.key_press(egui::Key::Escape);
        wait_until_idle(&mut h);
        run(&mut h, "/msg jonas");
        wait_for_path(&mut h, &format!("/d/{DM}"));
    }

    /// A link from before may be in someone's chat: replacing it on screen
    /// does not revoke it.
    #[test]
    fn a_replaced_link_from_before_is_kept() {
        let mut s = InviteState::new(Uuid::nil(), "Wohnzimmer");
        s.own = Some(Vec::new());
        s.invite = Some((invite("vonvorher222"), Terms::default()));
        s.made = false;
        let hour = terms(0, 3);
        s.terms = hour.clone();
        assert_eq!(settle(&mut s, hour, Ok(invite("einestunde22"))), None);
        assert!(s.made);
    }

    /// Decision 7: a link from before states what is left of it, a link
    /// made here its terms.
    #[test]
    fn a_link_from_before_says_what_is_left() {
        let now = chrono::Utc::now();
        let now_ms = now.timestamp_millis() as f64;
        let mut s = InviteState::new(Uuid::nil(), "Wohnzimmer");
        let mut reused = link(
            "vonvorher222",
            &(now - chrono::Duration::days(1)).to_rfc3339(),
            Some(&(now + chrono::Duration::days(6)).to_rfc3339()),
            None,
        );
        reused.uses = 3;
        s.invite = Some((reused, Terms::default()));
        s.made = false;
        assert_eq!(link_line(&s, now_ms), "3/∞ benutzt · läuft in 6 Tagen ab");
        let given = &mut s.invite.as_mut().expect("the link").1.roles;
        given.insert(Uuid::from_u128(1));
        assert_eq!(
            link_line(&s, now_ms),
            "3/∞ benutzt · läuft in 6 Tagen ab · vergibt 1 Rolle"
        );
        s.invite = Some((invite("siebentage22"), Terms::default()));
        s.made = true;
        assert_eq!(link_line(&s, now_ms), "gültig 7 Tage · unbegrenzt nutzbar");
    }

    /// A 7-day link the member made a day ago, as `…/invites/mine` lists it.
    fn week_from_before() -> serde_json::Value {
        use crate::app::testkit::HOME;
        let made = chrono::Utc::now() - chrono::Duration::days(1);
        serde_json::json!({
            "code": "vonvorher222", "server_id": HOME, "created_by": HOME,
            "created_at": made.to_rfc3339(),
            "expires_at": (made + chrono::Duration::hours(168)).to_rfc3339(),
            "max_uses": null, "uses": 3,
            "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
        })
    }

    /// The stand-in API of the invite dialog: `mine` answers
    /// `GET …/invites/mine` (`None`: a v0.15 server's 404), each new link
    /// is `code`.
    fn invite_api(
        mine: Option<serde_json::Value>,
        code: &'static str,
    ) -> crate::app::testkit::FakeApi {
        use crate::app::testkit::{FakeApi, HOME, Reply, workspace};
        FakeApi::start(true, move |method, path, _| {
            if method == "GET" && path == format!("/servers/{HOME}/invites/mine") {
                return Some(match &mine {
                    Some(list) => Reply::json(list.clone()),
                    None => Reply::error(404, "not_found"),
                });
            }
            if method == "POST" && path == format!("/servers/{HOME}/invites") {
                return Some(Reply::json(serde_json::json!({
                    "code": code, "server_id": HOME, "created_by": HOME,
                    "created_at": "2026-01-01T00:00:00Z",
                    "expires_at": "2026-01-08T00:00:00Z",
                    "max_uses": null, "uses": 0,
                    "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
                })));
            }
            if method == "DELETE" && path.starts_with("/invites/") {
                return Some(Reply::json(serde_json::Value::Null));
            }
            workspace(method, path)
        })
    }

    /// The server's page with the invite dialog opened on it.
    fn open_on_home(
        api: &crate::app::testkit::FakeApi,
    ) -> egui_kittest::Harness<'static, crate::Launcher> {
        use crate::app::testkit::{HOME, launcher, wait_for_label};
        let mut harness = launcher(api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        open_invite(
            &harness.ctx.clone(),
            HOME.parse().expect("id"),
            "Wohnzimmer",
        );
        harness
    }

    fn deleted_any(api: &crate::app::testkit::FakeApi) -> bool {
        api.seen
            .lock()
            .iter()
            .any(|r| r.starts_with("DELETE /invites/"))
    }

    #[test]
    fn closing_revokes_a_link_nobody_copied() {
        use crate::app::testkit::{HOME, wait_for, wait_until_idle};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-close");
        let api = invite_api(Some(serde_json::json!([])), "siebentage22");
        let mut harness = open_on_home(&api);
        wait_for(&mut harness, "the new link", |_| {
            api.saw(&format!("POST /servers/{HOME}/invites"))
        });
        wait_until_idle(&mut harness);
        assert!(!deleted_any(&api));
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the revoke", |_| {
            api.saw("DELETE /invites/siebentage22")
        });
    }

    #[test]
    fn leaving_the_server_revokes_the_link_too() {
        use crate::app::testkit::{HOME, wait_for, wait_until_idle};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-route");
        let api = invite_api(Some(serde_json::json!([])), "siebentage22");
        let mut harness = open_on_home(&api);
        wait_for(&mut harness, "the new link", |_| {
            api.saw(&format!("POST /servers/{HOME}/invites"))
        });
        wait_until_idle(&mut harness);
        // Off the server's pages: "/" would lead back to the last server.
        harness.state_mut().app().expect("app").navigate("/d");
        wait_for(&mut harness, "the revoke", |_| {
            api.saw("DELETE /invites/siebentage22")
        });
    }

    #[test]
    fn a_link_from_before_is_never_revoked() {
        use crate::app::testkit::{HOME, wait_for, wait_until_idle};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-before");
        let api = invite_api(
            Some(serde_json::json!([week_from_before()])),
            "neuerlink222",
        );
        let mut harness = open_on_home(&api);
        wait_for(&mut harness, "the lookup", |_| {
            api.saw(&format!("GET /servers/{HOME}/invites/mine"))
        });
        wait_until_idle(&mut harness);
        assert!(!api.saw(&format!("POST /servers/{HOME}/invites")));
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);
        assert!(!crate::screens::shell::dialog_open(&harness.ctx));
        assert!(!deleted_any(&api));
    }

    #[test]
    fn neuer_link_makes_a_fresh_one() {
        use crate::app::testkit::{HOME, wait_for, wait_until_idle};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-fresh");
        let api = invite_api(
            Some(serde_json::json!([week_from_before()])),
            "neuerlink222",
        );
        let mut harness = open_on_home(&api);
        wait_for(&mut harness, "the lookup", |_| {
            api.saw(&format!("GET /servers/{HOME}/invites/mine"))
        });
        wait_until_idle(&mut harness);
        click(&mut harness, "Neuer Link");
        wait_for(&mut harness, "the new link", |_| {
            api.saw(&format!("POST /servers/{HOME}/invites"))
        });
        wait_until_idle(&mut harness);
        assert!(!deleted_any(&api));
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the new link's revoke", |_| {
            api.saw("DELETE /invites/neuerlink222")
        });
        wait_until_idle(&mut harness);
        assert!(!api.saw("DELETE /invites/vonvorher222"));
    }

    /// Decision 5: whatever the lookup answers, the dialog ends with a link.
    #[test]
    fn a_failed_lookup_still_makes_a_link() {
        use crate::app::testkit::{HOME, wait_for};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-404");
        let api = invite_api(None, "siebentage22");
        let mut harness = open_on_home(&api);
        wait_for(&mut harness, "the new link", |_| {
            api.saw(&format!("POST /servers/{HOME}/invites"))
        });
    }

    #[test]
    fn a_copied_link_survives_closing() {
        use crate::app::testkit::{HOME, wait_for, wait_until_idle};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-copied");
        let api = invite_api(Some(serde_json::json!([])), "siebentage22");
        let mut harness = open_on_home(&api);
        crate::screens::chat::clipboard::set_copier(&harness.ctx.clone(), |_, _| true);
        wait_for(&mut harness, "the new link", |_| {
            api.saw(&format!("POST /servers/{HOME}/invites"))
        });
        click(&mut harness, "Link kopieren");
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);
        assert!(!crate::screens::shell::dialog_open(&harness.ctx));
        assert!(!deleted_any(&api));
    }

    /// modalClose.ts: Esc or "Schließen" on a dialog with input asks
    /// "Änderungen verwerfen?" first; an empty one closes at once.
    #[test]
    fn a_dialog_with_input_asks_before_it_closes() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{FakeApi, launcher, wait_for_label};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("dialog-discard");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/");
        wait_for_label(&mut harness, "Einstellungen");
        let question = "Änderungen verwerfen?";
        // Empty: Esc closes it.
        open_add(&harness.ctx.clone(), AddStep::Join);
        wait_for_label(&mut harness, "Einladungslink oder Code");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        assert!(harness.query_by_label("Einladungslink oder Code").is_none());
        assert!(harness.query_by_label(question).is_none());
        // With a code typed: Esc asks, and Esc again keeps the dialog.
        open_add(&harness.ctx.clone(), AddStep::Join);
        wait_for_label(&mut harness, "Einladungslink oder Code");
        fn field<'a>(h: &'a egui_kittest::Harness<'_, crate::Launcher>) -> egui_kittest::Node<'a> {
            use egui_kittest::kittest::NodeT;
            h.query_all_by_label("Einladungslink oder Code")
                .find(|n| n.accesskit_node().role() == Role::TextInput)
                .expect("the field")
        }
        field(&harness).focus();
        harness.step();
        field(&harness).type_text("abc");
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        harness.get_by_label(question);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        assert!(harness.query_by_label(question).is_none());
        assert!(harness.query_by_label("Einladungslink oder Code").is_some());
        // "Schließen" asks too; "Verwerfen" closes it.
        crate::app::testkit::click_node(&mut harness, "the close button", |h| {
            use egui_kittest::kittest::NodeT;
            h.query_all_by_label("Schließen")
                .find(|n| n.accesskit_node().role() == Role::Button)
                .map(crate::app::testkit::id_of)
        });
        harness.run_steps(4);
        harness.get_by_label(question);
        click_role(&mut harness, Role::Button, "Verwerfen");
        harness.run_steps(4);
        assert!(harness.query_by_label(question).is_none());
        assert!(harness.query_by_label("Einladungslink oder Code").is_none());
        assert!(!crate::screens::shell::dialog_open(&harness.ctx));
    }

    #[test]
    fn invite_summaries() {
        assert_eq!(
            summary(&Terms::default()),
            "gültig 7 Tage · unbegrenzt nutzbar"
        );
        assert_eq!(summary(&terms(3, 0)), "unbegrenzt gültig · 1-mal nutzbar");
    }

    /// "Zugriff" (ChannelAccessField, channelRequest): the field reads the
    /// roles, its checklist follows `toggleAccess`, Esc closes only the
    /// list, and the submit sends `role_ids` only when the access changed.
    #[test]
    fn the_channel_dialog_sends_the_access() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        use parking_lot::Mutex;
        use std::sync::Arc;

        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, SPIELE, STAMMGAESTE, launcher, wait_for, wait_for_label,
            workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("channel-access");
        let sent: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "PATCH" || method == "POST" {
                log.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        // The whole dialog, which scrolls in a lower window.
        harness.set_size(egui::vec2(1280.0, 1200.0));
        wait_for_label(&mut harness, "musik");
        let spiele: Channel = serde_json::from_value(serde_json::json!({
            "id": SPIELE, "server_id": HOME, "category_id": null, "name": "spiele",
            "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": true, "role_ids": [MODERATION, STAMMGAESTE],
        }))
        .expect("channel");
        let home: Uuid = HOME.parse().expect("id");
        open_channel(&harness.ctx.clone(), home, Some(&spiele), None);
        wait_for_label(&mut harness, "Zugriff");
        let trigger = harness.get_by_role_and_label(Role::Button, "Zugriff");
        assert!(
            trigger
                .accesskit_node()
                .description()
                .is_some_and(|d| d.starts_with("Moderation, Stammgäste "))
        );
        click_role(&mut harness, Role::Button, "Zugriff");
        harness.run_steps(4);
        let checked = |h: &egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            h.get_by_role_and_label(Role::CheckBox, name)
                .accesskit_node()
                .toggled()
                .is_some_and(|t| t == egui::accesskit::Toggled::True)
        };
        assert!(!checked(&harness, "Alle Mitglieder"));
        assert!(checked(&harness, "Moderation"));
        assert!(checked(&harness, "Stammgäste"));
        click_role(&mut harness, Role::CheckBox, "Stammgäste");
        harness.run_steps(4);
        assert!(checked(&harness, "Moderation"));
        assert!(!checked(&harness, "Stammgäste"));
        // Esc closes the list, not the dialog.
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        assert!(harness.query_by_label("Stammgäste").is_none());
        let trigger = harness.get_by_role_and_label(Role::Button, "Zugriff");
        assert!(
            trigger
                .accesskit_node()
                .description()
                .is_some_and(|d| d.starts_with("Moderation "))
        );
        click_role(&mut harness, Role::Button, "Speichern");
        let patch = format!("PATCH /channels/{SPIELE}");
        wait_for(&mut harness, "the patch", |_| {
            sent.lock().iter().any(|(r, _)| *r == patch)
        });
        let body: serde_json::Value = {
            let sent = sent.lock();
            let (_, body) = sent.iter().find(|(r, _)| *r == patch).expect("patch");
            serde_json::from_str(body).expect("json")
        };
        assert_eq!(body["role_ids"], serde_json::json!([MODERATION]));
        assert!(body.get("send_role_ids").is_none(), "{body}");

        // A new channel sends its list as shown: "Alle Mitglieder" open;
        // choosing a role clears "Alle Mitglieder" and limits it.
        for limit in [false, true] {
            open_channel(&harness.ctx.clone(), home, None, None);
            wait_for_label(&mut harness, "Zugriff");
            harness.run_steps(4);
            harness
                .get_by_role_and_label(Role::TextInput, "Name")
                .focus();
            harness.step();
            harness
                .get_by_role_and_label(Role::TextInput, "Name")
                .type_text(if limit { "geheim" } else { "offen" });
            harness.run_steps(2);
            if limit {
                click_role(&mut harness, Role::Button, "Zugriff");
                harness.run_steps(4);
                assert!(checked(&harness, "Alle Mitglieder"));
                click_role(&mut harness, Role::CheckBox, "Moderation");
                harness.run_steps(4);
                assert!(!checked(&harness, "Alle Mitglieder"));
                harness.key_press(egui::Key::Escape);
                harness.run_steps(4);
            }
            // "Sehen den Kanal" and "Schreiben" run the dialog past the
            // window; Enter in "Name" saves it as the button does.
            harness
                .get_by_role_and_label(Role::TextInput, "Name")
                .focus();
            harness.step();
            harness.key_press(egui::Key::Enter);
            let post = format!("POST /servers/{HOME}/channels");
            let count = if limit { 2 } else { 1 };
            wait_for(&mut harness, "the create", |_| {
                sent.lock().iter().filter(|(r, _)| *r == post).count() == count
            });
            let body: serde_json::Value = {
                let sent = sent.lock();
                let (_, body) = sent.iter().rfind(|(r, _)| *r == post).expect("post");
                serde_json::from_str(body).expect("json")
            };
            assert_eq!(body["limited"], serde_json::json!(limit), "{body}");
            if limit {
                assert_eq!(body["role_ids"], serde_json::json!([MODERATION]));
            } else {
                assert_eq!(body["role_ids"], serde_json::json!([]), "{body}");
            }
            harness.run_steps(4);
        }
    }

    /// GEL-158: an edited voice channel has "Benutzerlimit" and
    /// "Audioqualität"; only what changed is sent, and a limit outside 1 to
    /// 99 is refused.
    #[test]
    fn the_channel_dialog_sets_a_user_limit_and_an_audio_quality() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};

        use crate::app::testkit::{
            FakeApi, HOME, SPIELE, launcher, wait_for, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("channel-voice-settings");
        let sent: Log = Log::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "PATCH" {
                log.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
            }
            workspace(method, path)
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        wait_for_label(&mut h, "musik");
        const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
        let patch = format!("PATCH /channels/{LOUNGE}");
        let home: Uuid = HOME.parse().expect("id");
        let mut lounge = serde_json::json!({
            "id": LOUNGE, "server_id": HOME, "category_id": null, "name": "Lounge",
            "kind": "voice", "created_at": "2026-01-01T00:00:00Z",
            "limited": false, "role_ids": [],
            "user_limit": null, "audio_quality": "standard",
        });
        let open = |h: &mut egui_kittest::Harness<'_, crate::Launcher>,
                    channel: &serde_json::Value| {
            let channel: Channel = serde_json::from_value(channel.clone()).expect("channel");
            open_channel(&h.ctx.clone(), home, Some(&channel), None);
            wait_for_label(h, "Sprechen");
            h.run_steps(4);
        };
        open(&mut h, &lounge);
        let type_limit = |h: &mut egui_kittest::Harness<'_, crate::Launcher>, text: &str| {
            h.get_by_role_and_label(Role::TextInput, "Benutzerlimit")
                .focus();
            h.step();
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.step();
            h.get_by_role_and_label(Role::TextInput, "Benutzerlimit")
                .type_text(text);
            h.run_steps(2);
        };
        const INVALID: &str = "Gib eine Zahl von 1 bis 99 ein oder lass das Feld leer.";
        let note = |h: &egui_kittest::Harness<'_, crate::Launcher>, role, label: &str| {
            h.get_by_role_and_label(role, label)
                .accesskit_node()
                .description()
                .unwrap_or_default()
        };
        type_limit(&mut h, "100");
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(note(&h, Role::TextInput, "Benutzerlimit"), INVALID);
        assert!(sent.lock().is_empty());
        type_limit(&mut h, "5");
        assert_ne!(note(&h, Role::TextInput, "Benutzerlimit"), INVALID);
        click_role(&mut h, Role::ComboBox, "Audioqualität");
        wait_for_label(&mut h, "Musik");
        crate::app::testkit::click(&mut h, "Musik");
        h.run_steps(4);
        let cost = note(&h, Role::ComboBox, "Audioqualität");
        assert!(cost.contains("256 kbit/s"), "{cost}");
        h.get_by_role_and_label(Role::TextInput, "Benutzerlimit")
            .focus();
        h.step();
        h.key_press(egui::Key::Enter);
        wait_for(&mut h, "the patch", |_| !sent.lock().is_empty());
        let body = body_of(&sent, &patch);
        assert_eq!(body["user_limit"], 5, "{body}");
        assert_eq!(body["audio_quality"], "music", "{body}");
        h.run_steps(4);

        // A blank field lifts the limit; the quality did not change.
        sent.lock().clear();
        lounge["audio_quality"] = "music".into();
        lounge["user_limit"] = 5.into();
        open(&mut h, &lounge);
        h.get_by_role_and_label(Role::TextInput, "Benutzerlimit")
            .focus();
        h.step();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.key_press(egui::Key::Backspace);
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        wait_for(&mut h, "the second patch", |_| !sent.lock().is_empty());
        let body = body_of(&sent, &patch);
        assert_eq!(body["user_limit"], 0, "{body}");
        assert!(body.get("audio_quality").is_none(), "{body}");
    }

    /// GEL-92: the dialog has "Schreiben" for a text channel and
    /// "Sprechen" for a voice channel under "Zugriff", with the same
    /// checklist; everyone is "Alle, die den Kanal sehen". The submit sends
    /// `send_role_ids` only when the list changed, both lists together.
    #[test]
    fn the_channel_dialog_sends_who_talks() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        use parking_lot::Mutex;
        use std::sync::Arc;

        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, Reply, SPIELE, STAMMGAESTE, launcher, lena, wait_for,
            wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        const EVERYONE: &str = "Alle, die den Kanal sehen";
        let _config = TempConfig::new("channel-talk");
        let sent: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(serde_json::json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            if method == "PATCH" || method == "POST" {
                log.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
            }
            workspace(method, path)
        });
        let body_of = |request: &str| -> serde_json::Value {
            let sent = sent.lock();
            let (_, body) = sent.iter().rfind(|(r, _)| r == request).expect("sent");
            serde_json::from_str(body).expect("json")
        };
        let described = |h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str| {
            h.get_by_role_and_label(Role::Button, label)
                .accesskit_node()
                .description()
                .unwrap_or_default()
        };
        let checked = |h: &egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            h.get_by_role_and_label(Role::CheckBox, name)
                .accesskit_node()
                .toggled()
                .is_some_and(|t| t == egui::accesskit::Toggled::True)
        };
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        // The whole dialog, which scrolls in a lower window.
        harness.set_size(egui::vec2(1280.0, 1200.0));
        wait_for_label(&mut harness, "musik");
        let home: Uuid = HOME.parse().expect("id");

        // spiele: only Moderation writes; opened to all who see it.
        let spiele: Channel = serde_json::from_value(serde_json::json!({
            "id": SPIELE, "server_id": HOME, "category_id": null, "name": "spiele",
            "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": true, "role_ids": [MODERATION, STAMMGAESTE],
            "send_limited": true, "send_role_ids": [MODERATION],
        }))
        .expect("channel");
        open_channel(&harness.ctx.clone(), home, Some(&spiele), None);
        wait_for_label(&mut harness, "Schreiben");
        assert!(harness.query_by_label("Sprechen").is_none());
        assert!(
            described(&harness, "Schreiben").starts_with("Moderation "),
            "{}",
            described(&harness, "Schreiben")
        );
        click_role(&mut harness, Role::Button, "Schreiben");
        harness.run_steps(4);
        assert!(!checked(&harness, EVERYONE));
        assert!(checked(&harness, "Moderation"));
        assert!(!checked(&harness, "Stammgäste"));
        click_role(&mut harness, Role::CheckBox, EVERYONE);
        harness.run_steps(4);
        assert!(checked(&harness, EVERYONE));
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        assert!(described(&harness, "Schreiben").starts_with(&format!("{EVERYONE} ")));
        click_role(&mut harness, Role::Button, "Speichern");
        let patch = format!("PATCH /channels/{SPIELE}");
        wait_for(&mut harness, "the patch", |_| {
            sent.lock().iter().any(|(r, _)| *r == patch)
        });
        let body = body_of(&patch);
        assert_eq!(body["send_limited"], false, "{body}");
        assert_eq!(body["send_role_ids"], serde_json::json!([]), "{body}");
        assert!(body.get("role_ids").is_none(), "{body}");
        assert!(body.get("limited").is_none(), "{body}");
        harness.run_steps(4);

        // A new voice channel: "Sprechen"; only Stammgäste speak, and
        // everyone sees it.
        open_channel(&harness.ctx.clone(), home, None, None);
        wait_for_label(&mut harness, "Schreiben");
        harness.run_steps(4);
        click_role(&mut harness, Role::RadioButton, "Sprache");
        harness.run_steps(4);
        assert!(harness.query_by_label("Schreiben").is_none());
        assert!(described(&harness, "Sprechen").starts_with(&format!("{EVERYONE} ")));
        harness
            .get_by_role_and_label(Role::TextInput, "Name")
            .focus();
        harness.step();
        harness
            .get_by_role_and_label(Role::TextInput, "Name")
            .type_text("Bühne");
        harness.run_steps(2);
        click_role(&mut harness, Role::Button, "Sprechen");
        harness.run_steps(4);
        click_role(&mut harness, Role::CheckBox, "Stammgäste");
        harness.run_steps(4);
        assert!(!checked(&harness, EVERYONE));
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        click_role(&mut harness, Role::Button, "Erstellen");
        let post = format!("POST /servers/{HOME}/channels");
        wait_for(&mut harness, "the create", |_| {
            sent.lock().iter().any(|(r, _)| *r == post)
        });
        let body = body_of(&post);
        assert_eq!(body["kind"], "voice");
        assert_eq!(body["send_limited"], true, "{body}");
        assert_eq!(body["send_role_ids"], serde_json::json!([STAMMGAESTE]));
        // A new channel sends both lists as shown (GEL-95): "Zugriff" open.
        assert_eq!(body["limited"], false, "{body}");
        assert_eq!(body["role_ids"], serde_json::json!([]), "{body}");
    }

    const TEXTKANAELE: &str = "00000000-0000-4000-8000-0000000000b1";
    const PLAUDERN: &str = "00000000-0000-4000-8000-0000000000b3";
    const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";

    type Log = std::sync::Arc<parking_lot::Mutex<Vec<(String, String)>>>;

    /// [`workspace`] on a server of this version that logs every write and the
    /// detail's reads, with `lists` setting the categories' lists by index
    /// (GEL-95).
    fn category_api(
        lists: &'static [(usize, &'static [&'static str], &'static [&'static str])],
    ) -> (crate::app::testkit::FakeApi, Log) {
        use crate::app::testkit::{FakeApi, HOME, Reply, lena, workspace};

        let sent: Log = Log::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(serde_json::json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            if method != "GET" || path == format!("/servers/{HOME}") {
                log.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
            }
            if path.ends_with("/apply-access") {
                return Some(Reply::status(204, serde_json::Value::Null));
            }
            if method == "PATCH" && path.starts_with("/categories/") {
                return Some(Reply::json(serde_json::json!({
                    "id": PLAUDERN, "server_id": HOME, "name": "Plaudern",
                    "created_at": "2026-01-01T00:00:00Z"
                })));
            }
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", format!("/servers/{HOME}").as_str()) {
                for (index, see, talk) in lists {
                    let category = &mut reply.body["categories"][*index];
                    category["limited"] = serde_json::json!(!see.is_empty());
                    category["role_ids"] = serde_json::json!(see);
                    category["send_limited"] = serde_json::json!(!talk.is_empty());
                    category["send_role_ids"] = serde_json::json!(talk);
                }
            }
            Some(reply)
        });
        (api, sent)
    }

    fn body_of(sent: &Log, request: &str) -> serde_json::Value {
        let sent = sent.lock();
        let (_, body) = sent.iter().rfind(|(r, _)| r == request).expect("sent");
        serde_json::from_str(body).expect("json")
    }

    fn described(h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> String {
        use egui_kittest::kittest::{NodeT, Queryable};
        h.get_by_role_and_label(egui::accesskit::Role::Button, label)
            .accesskit_node()
            .description()
            .unwrap_or_default()
    }

    /// Picks `role` in the open field `field`'s checklist, then closes it.
    fn pick(harness: &mut egui_kittest::Harness<'_, crate::Launcher>, field: &str, role: &str) {
        use egui::accesskit::Role;
        click_role(harness, Role::Button, field);
        harness.run_steps(4);
        click_role(harness, Role::CheckBox, role);
        harness.run_steps(4);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
    }

    /// GEL-95: the category dialog has "Zugriff" and "Schreiben und
    /// Sprechen" and sends them. On edit it offers to apply them to exactly
    /// the category's channels that differ, unchecked; only a check sends
    /// those ids, after the category's patch.
    #[test]
    fn the_category_dialog_sends_its_lists_and_applies_them_when_checked() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};

        use crate::app::testkit::{
            HOME, MODERATION, SPIELE, STAMMGAESTE, launcher, wait_for, wait_for_label,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("category-lists");
        let (api, sent) = category_api(&[]);
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        wait_for_label(&mut harness, "musik");
        let home: Uuid = HOME.parse().expect("id");

        // A new category: both lists, no offer.
        open_category(&harness.ctx.clone(), home, None);
        wait_for_label(&mut harness, "Schreiben und Sprechen");
        harness.run_steps(4);
        assert!(described(&harness, "Zugriff").starts_with("Alle Mitglieder "));
        assert!(
            described(&harness, "Schreiben und Sprechen")
                .starts_with("Alle, die den Kanal sehen Für neue Kanäle:")
        );
        harness
            .get_by_role_and_label(Role::TextInput, "Name")
            .type_text("Bühne");
        harness.run_steps(2);
        pick(&mut harness, "Zugriff", "Moderation");
        pick(&mut harness, "Schreiben und Sprechen", "Stammgäste");
        click_role(&mut harness, Role::Button, "Erstellen");
        let post = format!("POST /servers/{HOME}/categories");
        wait_for(&mut harness, "the create", |_| {
            sent.lock().iter().any(|(r, _)| *r == post)
        });
        assert_eq!(
            body_of(&sent, &post),
            serde_json::json!({
                "name": "Bühne", "limited": true, "role_ids": [MODERATION],
                "send_limited": true, "send_role_ids": [STAMMGAESTE]
            })
        );
        harness.run_steps(4);

        // Plaudern is open; spiele in it is limited, musik is not.
        let plaudern: Category = serde_json::from_value(serde_json::json!({
            "id": PLAUDERN, "server_id": HOME, "name": "Plaudern",
            "created_at": "2026-01-01T00:00:00Z"
        }))
        .expect("category");
        let patch = format!("PATCH /categories/{PLAUDERN}");
        let apply = format!("POST /categories/{PLAUDERN}/apply-access");
        let reload = format!("GET /servers/{HOME}");
        let checked = |h: &egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            h.get_by_role_and_label(Role::CheckBox, name)
                .accesskit_node()
                .toggled()
                .is_some_and(|t| t == egui::accesskit::Toggled::True)
        };
        for check in [false, true] {
            open_category(&harness.ctx.clone(), home, Some(&plaudern));
            wait_for_label(&mut harness, "Auch auf 1 Kanal übertragen");
            assert!(harness.query_by_label("#spiele").is_some());
            assert!(harness.query_by_label("#musik").is_none());
            pick(&mut harness, "Zugriff", "Moderation");
            const BOTH: &str = "Auch auf 2 Kanäle übertragen";
            wait_for_label(&mut harness, BOTH);
            assert!(harness.query_by_label("#spiele").is_some());
            assert!(harness.query_by_label("#musik").is_some());
            assert!(!checked(&harness, BOTH));
            if check {
                click_role(&mut harness, Role::CheckBox, BOTH);
                harness.run_steps(4);
                assert!(checked(&harness, BOTH));
            }
            let before = sent.lock().len();
            click_role(&mut harness, Role::Button, "Speichern");
            // The detail is read again once the save is through.
            wait_for(&mut harness, "the save", |_| {
                sent.lock()[before..].iter().any(|(r, _)| *r == reload)
            });
            let requests: Vec<String> = sent.lock()[before..]
                .iter()
                .map(|(r, _)| r.clone())
                .collect();
            assert_eq!(
                body_of(&sent, &patch),
                serde_json::json!({"limited": true, "role_ids": [MODERATION]})
            );
            if check {
                assert_eq!(
                    requests[..2],
                    [patch.clone(), apply.clone()],
                    "{requests:?}"
                );
                assert_eq!(
                    body_of(&sent, &apply),
                    serde_json::json!({"channel_ids": [SPIELE, MUSIK]})
                );
            } else {
                assert_eq!(requests[0], patch, "{requests:?}");
                assert!(!requests.contains(&apply), "{requests:?}");
            }
            harness.run_steps(4);
        }
    }

    /// GEL-95: a new channel shows and sends the chosen category's lists,
    /// also when the category changes in the dialog, until the user edits
    /// one. Editing a channel, moving it included, keeps its own lists and
    /// sends none.
    #[test]
    fn the_channel_dialog_takes_a_category_lists_only_for_a_new_channel() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{
            HOME, MODERATION, SPIELE, STAMMGAESTE, click_last, launcher, wait_for, wait_for_label,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("category-prefill");
        // Plaudern: Moderation see, Stammgäste write; Textkanäle is open.
        let (api, sent) = category_api(&[(2, &[MODERATION], &[STAMMGAESTE])]);
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        // The whole dialog, which scrolls in a lower window.
        harness.set_size(egui::vec2(1280.0, 1200.0));
        wait_for_label(&mut harness, "musik");
        let home: Uuid = HOME.parse().expect("id");
        let plaudern: Uuid = PLAUDERN.parse().expect("id");
        let post = format!("POST /servers/{HOME}/channels");
        let choose = |harness: &mut egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            click_role(harness, Role::ComboBox, "Kategorie");
            harness.run_steps(4);
            click_last(harness, Role::Button, name);
            harness.run_steps(4);
        };
        let name = |harness: &mut egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            harness
                .get_by_role_and_label(Role::TextInput, "Name")
                .focus();
            harness.step();
            harness
                .get_by_role_and_label(Role::TextInput, "Name")
                .type_text(name);
            harness.run_steps(2);
        };

        // Opened in Plaudern: its lists, sent as shown.
        open_channel(&harness.ctx.clone(), home, None, Some(plaudern));
        wait_for_label(&mut harness, "Schreiben");
        harness.run_steps(4);
        assert!(described(&harness, "Zugriff").starts_with("Moderation "));
        assert!(described(&harness, "Schreiben").starts_with("Stammgäste "));
        name(&mut harness, "neu");
        // "Sehen den Kanal" lists who sees it, so the dialog runs past the
        // window; Enter in "Name" saves it as the button does.
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the create", |_| {
            sent.lock().iter().any(|(r, _)| *r == post)
        });
        let body = body_of(&sent, &post);
        assert_eq!(body["category_id"], PLAUDERN);
        assert_eq!(body["limited"], true, "{body}");
        assert_eq!(body["role_ids"], serde_json::json!([MODERATION]), "{body}");
        assert_eq!(body["member_ids"], serde_json::json!([]), "{body}");
        assert_eq!(
            body["send_role_ids"],
            serde_json::json!([STAMMGAESTE]),
            "{body}"
        );
        harness.run_steps(4);

        // Chosen in the dialog: the lists follow, until "Zugriff" is
        // edited; everyone then goes along as `limited: false`.
        open_channel(&harness.ctx.clone(), home, None, None);
        wait_for_label(&mut harness, "Schreiben");
        harness.run_steps(4);
        assert!(described(&harness, "Zugriff").starts_with("Alle Mitglieder "));
        choose(&mut harness, "Plaudern");
        assert!(described(&harness, "Zugriff").starts_with("Moderation "));
        assert!(described(&harness, "Schreiben").starts_with("Stammgäste "));
        pick(&mut harness, "Zugriff", "Alle Mitglieder");
        choose(&mut harness, "Textkanäle");
        choose(&mut harness, "Plaudern");
        assert!(described(&harness, "Zugriff").starts_with("Alle Mitglieder "));
        assert!(described(&harness, "Schreiben").starts_with("Stammgäste "));
        name(&mut harness, "offen");
        click_role(&mut harness, Role::Button, "Erstellen");
        wait_for(&mut harness, "the second create", |_| {
            sent.lock().iter().filter(|(r, _)| *r == post).count() == 2
        });
        let body = body_of(&sent, &post);
        assert_eq!(body["category_id"], PLAUDERN);
        assert_eq!(body["limited"], false, "{body}");
        assert_eq!(body["role_ids"], serde_json::json!([]), "{body}");
        assert_eq!(
            body["send_role_ids"],
            serde_json::json!([STAMMGAESTE]),
            "{body}"
        );
        harness.run_steps(4);

        // musik, open, in Plaudern: its own lists; moved, it sends none.
        let musik: Channel = serde_json::from_value(serde_json::json!({
            "id": MUSIK, "server_id": HOME, "category_id": PLAUDERN, "name": "musik",
            "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": false, "role_ids": [],
        }))
        .expect("channel");
        open_channel(&harness.ctx.clone(), home, Some(&musik), Some(plaudern));
        wait_for_label(&mut harness, "Schreiben");
        harness.run_steps(4);
        assert!(described(&harness, "Zugriff").starts_with("Alle Mitglieder "));
        choose(&mut harness, "Textkanäle");
        choose(&mut harness, "Plaudern");
        assert!(described(&harness, "Zugriff").starts_with("Alle Mitglieder "));
        choose(&mut harness, "Textkanäle");
        click_role(&mut harness, Role::Button, "Speichern");
        let patch = format!("PATCH /channels/{MUSIK}");
        wait_for(&mut harness, "the move", |_| {
            sent.lock().iter().any(|(r, _)| *r == patch)
        });
        assert_eq!(
            body_of(&sent, &patch),
            serde_json::json!({"name": "musik", "category_id": TEXTKANAELE})
        );
    }

    /// GEL-99, on a server of this version: "Zugriff" has "Nur Inhaber", which
    /// unchecking the last role leaves; while limited, single members are
    /// found by name and added; "Sehen den Kanal" follows the unsaved
    /// choice; the save sends the flag, roles and members. The hint under
    /// the roles leads to Server settings > Rollen.
    #[test]
    fn the_channel_dialog_opens_a_channel_to_single_members() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        use parking_lot::Mutex;
        use std::sync::Arc;

        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, Reply, SPIELE, STAMMGAESTE, launcher, lena, wait_for,
            wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        const JONAS: &str = "00000000-0000-4000-8000-000000000038";
        const ADA: &str = "00000000-0000-4000-8000-000000000039";
        let _config = TempConfig::new("channel-members");
        let sent: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(serde_json::json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            if method == "PATCH" || method == "POST" {
                log.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
            }
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                let members = reply.body["members"].as_array_mut().expect("members");
                for (user, name, roles) in [
                    (JONAS, "Jonas", serde_json::json!([MODERATION])),
                    (ADA, "Ada", serde_json::json!([])),
                ] {
                    members.push(serde_json::json!({
                        "user_id": user, "name": name, "username": name.to_lowercase(), "deactivated": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": roles
                    }));
                }
            }
            Some(reply)
        });
        let checked = |h: &egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            h.get_by_role_and_label(Role::CheckBox, name)
                .accesskit_node()
                .toggled()
                .is_some_and(|t| t == egui::accesskit::Toggled::True)
        };
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        // The whole dialog, which scrolls in a lower window.
        harness.set_size(egui::vec2(1280.0, 1200.0));
        wait_for_label(&mut harness, "musik");
        let home: Uuid = HOME.parse().expect("id");
        let spiele: Channel = serde_json::from_value(serde_json::json!({
            "id": SPIELE, "server_id": HOME, "category_id": null, "name": "spiele",
            "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": true, "role_ids": [MODERATION, STAMMGAESTE], "member_ids": [],
        }))
        .expect("channel");
        open_channel(&harness.ctx.clone(), home, Some(&spiele), None);
        wait_for_label(&mut harness, "Sehen den Kanal (2)");
        harness.get_by_label("Lena, Inhaber");
        harness.get_by_label("Jonas");
        assert!(harness.query_by_label("Ada").is_none());

        // Both roles unchecked: "Nur Inhaber", not "Alle Mitglieder".
        click_role(&mut harness, Role::Button, "Zugriff");
        harness.run_steps(4);
        assert!(!checked(&harness, "Nur Inhaber"));
        click_role(&mut harness, Role::CheckBox, "Moderation");
        harness.run_steps(2);
        click_role(&mut harness, Role::CheckBox, "Stammgäste");
        harness.run_steps(4);
        assert!(checked(&harness, "Nur Inhaber"));
        assert!(!checked(&harness, "Alle Mitglieder"));
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        wait_for_label(&mut harness, "Sehen den Kanal (1)");
        assert!(harness.query_by_label("Jonas").is_none());

        // Ada, found by name, sees it as a single member.
        click_role(&mut harness, Role::Button, "Mitglied hinzufügen");
        wait_for_label(&mut harness, "Mitglieder suchen");
        harness
            .get_by_role_and_label(Role::TextInput, "Mitglieder suchen")
            .focus();
        harness.step();
        harness
            .get_by_role_and_label(Role::TextInput, "Mitglieder suchen")
            .type_text("ad");
        harness.run_steps(4);
        assert!(harness.query_by_label("Jonas hinzufügen").is_none());
        click_role(&mut harness, Role::Button, "Ada hinzufügen");
        wait_for_label(&mut harness, "Sehen den Kanal (2)");
        harness.get_by_role_and_label(Role::Button, "Ada entfernen");
        harness.get_by_label("Ada");
        // She is offered no more; Esc closes the search, not the dialog.
        assert!(harness.query_by_label("Ada hinzufügen").is_none());
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the closed search", |h| {
            h.query_by_label("Mitglieder suchen").is_none()
        });
        click_role(&mut harness, Role::Button, "Speichern");
        let patch = format!("PATCH /channels/{SPIELE}");
        wait_for(&mut harness, "the patch", |_| {
            sent.lock().iter().any(|(r, _)| *r == patch)
        });
        let body: serde_json::Value = {
            let sent = sent.lock();
            let (_, body) = sent.iter().find(|(r, _)| *r == patch).expect("patch");
            serde_json::from_str(body).expect("json")
        };
        assert_eq!(body["limited"], true, "{body}");
        assert_eq!(body["role_ids"], serde_json::json!([]), "{body}");
        assert_eq!(body["member_ids"], serde_json::json!([ADA]), "{body}");
        assert!(body.get("send_limited").is_none(), "{body}");
        harness.run_steps(4);

        // The owner may manage the server: the hint is a link to Rollen.
        open_channel(&harness.ctx.clone(), home, Some(&spiele), None);
        wait_for_label(&mut harness, "Zugriff");
        click_role(&mut harness, Role::Button, "Zugriff");
        harness.run_steps(4);
        let link = "Rollen legst du in den Servereinstellungen an.";
        assert!(harness.query_by_role_and_label(Role::Link, link).is_some());
        click_role(&mut harness, Role::Link, link);
        wait_for(&mut harness, "server settings", |h| {
            h.query_by_role_and_label(Role::Heading, "Kanal bearbeiten")
                .is_none()
        });
        let location = harness
            .state_mut()
            .app()
            .expect("app")
            .nav()
            .location()
            .clone();
        assert_eq!(location.path, format!("/s/{HOME}/settings"));
        assert_eq!(location.fragment, "server-settings-rollen");
    }

    /// The server takes 200 single members: the dialog says so and offers
    /// nobody more until one of them goes.
    #[test]
    fn the_channel_dialog_says_when_no_more_single_members_fit() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};

        use crate::app::testkit::{FakeApi, HOME, SPIELE, launcher, wait_for_label, workspace};
        use crate::platform::paths::testing::TempConfig;

        const MAX: &str = "Höchstens 200 einzelne Mitglieder.";
        let _config = TempConfig::new("channel-members-max");
        let user = |n: u128| Uuid::from_u128(0x5000 + n);
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                let members = reply.body["members"].as_array_mut().expect("members");
                members.push(serde_json::json!({
                    "user_id": user(0), "name": "Ada", "username": "ada", "deactivated": false,
                    "avatar_url": null, "joined_at": "2026-01-01T00:00:00Z",
                    "status_text": null, "accent_color": null, "avatar_decoration": null,
                    "role": "member", "role_ids": []
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        harness.set_size(egui::vec2(1280.0, 1200.0));
        wait_for_label(&mut harness, "musik");
        let spiele: Channel = serde_json::from_value(serde_json::json!({
            "id": SPIELE, "server_id": HOME, "category_id": null, "name": "spiele",
            "kind": "text", "created_at": "2026-01-01T00:00:00Z", "limited": true,
            "role_ids": [], "member_ids": (0..200).map(user).collect::<Vec<_>>(),
        }))
        .expect("channel");
        let home: Uuid = HOME.parse().expect("id");
        open_channel(&harness.ctx.clone(), home, Some(&spiele), None);
        wait_for_label(&mut harness, MAX);
        let full = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.get_by_role_and_label(Role::Button, "Mitglied hinzufügen")
                .accesskit_node()
                .is_disabled()
        };
        assert!(full(&harness));

        click_role(&mut harness, Role::Button, "Ada entfernen");
        harness.run_steps(4);
        assert!(harness.query_by_label(MAX).is_none());
        assert!(!full(&harness));
    }
}
