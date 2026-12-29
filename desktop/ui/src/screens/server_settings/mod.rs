//! Server settings (web pages/ServerSettingsPage.tsx, settings.css): name
//! and icon, the server's own emoji, roles, invites, safety, members, bans,
//! the audit log and the danger zone, each for whom [`sections`] shows it.

mod accent;
mod account_form;
mod audit;
mod bots;
mod bulk;
mod description;
mod directory;
mod emoji;
mod emoji_image;
mod flags;
mod form_actions;
mod hierarchy;
pub(crate) use hierarchy::link_roles;
mod join_approval;
mod join_question;
mod join_requests;
mod members;
mod pictures;
mod prune;
pub(crate) mod roles;
mod rules;
mod safety;
mod server_text;
mod stats;
mod template;
pub(crate) mod transfer;
pub(crate) mod typed_name;
pub(crate) mod webhooks;

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::models::AFK_TIMES;
use gelabber_client::{
    ApiError, Ban, ChannelKind, Invite, NotificationLevel, OpState, Permission, Role, RoleColor,
    Server, ServerDetail, ServerPatch,
};
use gelabber_i18n::{Text, common, intl, server_settings as texts, servers};
use parking_lot::Mutex;
use uuid::Uuid;

use self::pictures::{Part, Picture};
use crate::app::{AppCtx, Nav, Then};
use crate::icons::Icon;
use crate::rules::{Failure, FormErrors, failure_message, field_message};
use crate::screens::auth::form_error;
use crate::screens::settings::close;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::settings::ensure_workspace;
use crate::task::{Pending, poll};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Avatar, Button, ButtonVariant, Presence, TextField, eased};

/// `PERMISSIONS` of servers/permissions.ts, in canonical order.
const PERMISSIONS: [(Permission, Text, Text); 19] = [
    (
        Permission::Administrator,
        texts::permission_administrator_label,
        texts::permission_administrator_hint,
    ),
    (
        Permission::ViewChannels,
        texts::permission_view_channels_label,
        texts::permission_view_channels_hint,
    ),
    (
        Permission::ManageServer,
        texts::permission_manage_server_label,
        texts::permission_manage_server_hint,
    ),
    (
        Permission::ModerateMembers,
        texts::permission_moderate_members_label,
        texts::permission_moderate_members_hint,
    ),
    (
        Permission::CreateInvites,
        texts::permission_create_invites_label,
        texts::permission_create_invites_hint,
    ),
    (
        Permission::ManageChannels,
        texts::permission_manage_channels_label,
        texts::permission_manage_channels_hint,
    ),
    (
        Permission::ManageMessages,
        texts::permission_manage_messages_label,
        texts::permission_manage_messages_hint,
    ),
    (
        Permission::PinMessages,
        texts::permission_pin_messages_label,
        texts::permission_pin_messages_hint,
    ),
    (
        Permission::MentionEveryone,
        texts::permission_mention_everyone_label,
        texts::permission_mention_everyone_hint,
    ),
    (
        Permission::SendMessages,
        texts::permission_send_messages_label,
        texts::permission_send_messages_hint,
    ),
    (
        Permission::SendFiles,
        texts::permission_send_files_label,
        texts::permission_send_files_hint,
    ),
    (
        Permission::AddReactions,
        texts::permission_add_reactions_label,
        texts::permission_add_reactions_hint,
    ),
    (
        Permission::EmbedLinks,
        texts::permission_embed_links_label,
        texts::permission_embed_links_hint,
    ),
    (
        Permission::ReadHistory,
        texts::permission_read_history_label,
        texts::permission_read_history_hint,
    ),
    (
        Permission::JoinVoice,
        texts::permission_join_voice_label,
        texts::permission_join_voice_hint,
    ),
    (
        Permission::Speak,
        texts::permission_speak_label,
        texts::permission_speak_hint,
    ),
    (
        Permission::Camera,
        texts::permission_camera_label,
        texts::permission_camera_hint,
    ),
    (
        Permission::VoiceActivity,
        texts::permission_voice_activity_label,
        texts::permission_voice_activity_hint,
    ),
    (
        Permission::GoLive,
        texts::permission_go_live_label,
        texts::permission_go_live_hint,
    ),
];

/// The labels of `permissions`, in canonical order.
pub(crate) fn permission_labels(permissions: &[Permission]) -> Vec<&'static str> {
    PERMISSIONS
        .iter()
        .filter(|(permission, _, _)| permissions.contains(permission))
        .map(|(_, label, _)| label())
        .collect()
}

/// Each section's label; the ids stay German, as the web's URL fragments.
const SECTIONS: [(&str, Text); 16] = [
    ("allgemein", texts::section_general),
    ("regeln", servers::rules_label),
    ("emojis", texts::section_emoji),
    ("rollen", texts::section_roles),
    ("bots", texts::section_bots),
    ("integrationen", texts::section_integrations),
    ("einladungen", texts::section_invites),
    ("sicherheit", texts::section_safety),
    ("vorlagen", texts::section_template),
    ("verzeichnis", texts::section_directory),
    ("gemeldet", texts::section_flags),
    ("statistik", texts::section_stats),
    ("mitglieder", texts::section_members),
    ("sperren", texts::section_bans),
    ("protokoll", texts::section_audit),
    ("gefahrenzone", texts::section_danger),
];

/// The requests to join, which an address can name as well (GEL-146): a
/// heading of their own in Verzeichnis, under the owner's form.
const JOIN_REQUESTS: &str = "beitrittsanfragen";

/// The anchor an address names with `fragment`: a section, or
/// [`JOIN_REQUESTS`].
fn anchor_named(fragment: &str) -> Option<&'static str> {
    let name = fragment.strip_prefix("server-settings-")?;
    SECTIONS
        .iter()
        .map(|(id, _)| *id)
        .chain([JOIN_REQUESTS])
        .find(|id| *id == name)
}

/// The section `anchor` is in, for the anchor row.
fn section_of(anchor: &'static str) -> &'static str {
    if anchor == JOIN_REQUESTS {
        "verzeichnis"
    } else {
        anchor
    }
}

/// The sections the caller sees, in page order: the one place that decides
/// who sees which (web pages/serverSettingsSections.ts
/// `serverSettingsSections`; later packages add their line here).
/// `manage_server` edits the server, its rules (GEL-160) and its spam
/// limits (Sicherheit, GEL-154); `moderate_members` kicks, bans and so
/// sees the ban list; everyone sees the members and can leave. The owner
/// (the listing) and `moderate_members` (the join requests) see
/// Verzeichnis, after Einladungen, once the instance answered whether it
/// runs a directory: switched off, the section only says so (GEL-219).
/// `directory` is that answer. Either right shows the audit log (GEL-140).
/// The owner holds every right, as the web's `can`. Flag moderators
/// (GEL-136: the owner, `moderate_members` or `manage_messages`) see
/// Gemeldete Nachrichten, after Verzeichnis. Every member sees the server's
/// own emoji (GEL-349). The owner alone saves the server as a template link
/// (GEL-142). `manage_server` reads the statistics (GEL-288).
fn sections(server: &Server, directory: Option<bool>) -> Vec<&'static str> {
    let manage = server.can(Permission::ManageServer);
    let moderate = server.role == Role::Owner || server.can(Permission::ModerateMembers);
    let mut out = Vec::new();
    if manage {
        out.extend(["allgemein", "regeln"]);
    }
    out.push("emojis");
    if manage {
        out.extend([
            "rollen",
            "bots",
            "integrationen",
            "einladungen",
            "sicherheit",
        ]);
    }
    if server.role == Role::Owner {
        out.push("vorlagen");
    }
    if directory.is_some() && moderate {
        out.push("verzeichnis");
    }
    if server.moderates_flags() {
        out.push("gemeldet");
    }
    if manage {
        out.push("statistik");
    }
    out.push("mitglieder");
    if moderate {
        out.push("sperren");
    }
    if manage || moderate {
        out.push("protokoll");
    }
    out.push("gefahrenzone");
    out
}

/// Where the channel dialog's "Rollen legst du in den Servereinstellungen
/// an." leads (GEL-99): Rollen, for whom [`sections`] shows it.
pub(crate) fn roles_href(server: &Server) -> Option<String> {
    sections(server, None)
        .contains(&"rollen")
        .then(|| format!("/s/{}/settings#server-settings-rollen", server.id))
}

type Load<T> = Option<Pending<Result<T, ApiError>>>;

#[derive(Default)]
struct State {
    server: Option<Uuid>,
    /// Allgemein's form: the name and the description typed, until saved.
    name: Option<String>,
    description: Option<String>,
    name_errors: FormErrors,
    name_status: Status,
    saving_name: bool,
    welcome_text: server_text::Form,
    accent: accent::Accent,
    /// Regeln: the text, the requirement and "Alle erneut fragen".
    rules: rules::Section,
    /// The default notification level picked, shown while its save runs.
    notify_pick: Option<NotificationLevel>,
    /// The AFK channel and time picked, until the server answered.
    afk_pick: Option<(Option<Uuid>, u32)>,
    /// The channel of the welcome messages picked, likewise.
    welcome_pick: Option<Option<Uuid>>,
    icon: Picture,
    banner: Picture,
    /// Emoji: adding, renaming and deleting the server's own.
    emoji: emoji::Emoji,
    /// The Rollen editor, the member rows' chips and pickers.
    roles: roles::Roles,
    /// Bots: the list, its dialogs and calls.
    bots: bots::Bots,
    /// Integrationen: the same for the webhooks (GEL-337).
    webhooks: webhooks::Webhooks,
    invites: Option<Result<Vec<Invite>, ApiError>>,
    invites_load: Load<Vec<Invite>>,
    invites_status: Status,
    /// "Neue Mitglieder brauchen eine Freigabe" (GEL-153).
    join_approval: join_approval::JoinApproval,
    revoke: Load<()>,
    copied: HashMap<String, f64>,
    bans: Option<Result<Vec<Ban>, ApiError>>,
    bans_load: Load<Vec<Ban>>,
    /// A ban on its way; the list reloads once it is in.
    ban: Load<()>,
    unban: Load<()>,
    /// "Alle aktiven Einladungslinks widerrufen" on its way (GEL-121): how
    /// many it revoked.
    revoke_all: Load<usize>,
    /// The ban section's line: how the revoke went.
    bans_status: Status,
    menu: Option<Uuid>,
    /// Who a kick/ban question is about.
    target: Option<Uuid>,
    /// "Neuen Link erstellen": the shell's invite dialog (one dialog in
    /// both places, as the web's `InviteDialog`).
    inviting: Option<Box<crate::screens::shell::dialogs::InviteState>>,
    /// Where the headings a jump can go to are in the scroll content: the
    /// sections' and [`JOIN_REQUESTS`].
    anchors: HashMap<&'static str, f32>,
    scroll_to: Option<&'static str>,
    /// The section last jumped to, and the offset the jump left.
    jumped: Option<(&'static str, f32)>,
    content_height: f32,
    /// How far the anchor row is scrolled to the left, where its links do
    /// not fit beside each other (a narrow window, GEL-259).
    nav_x: f32,
    opened_at: f64,
    /// The last frame that showed the page: a visit ends once one did not.
    shown_in: u64,
    /// The address's fragment, as last read.
    fragment: String,
    /// The anchor the address names (`#server-settings-gefahrenzone`): kept
    /// in view from when its heading has a place, while what loads above
    /// moves it, until the reader does something ([`acted`]).
    from_address: Option<&'static str>,
    /// "Server übergeben", while its dialog is open.
    transfer: Option<transfer::Dialog>,
    /// "Server löschen", while its dialog is open.
    deleting: Option<typed_name::DeleteDialog>,
    /// "Inaktive Mitglieder entfernen" (GEL-126).
    prune: Option<prune::Dialog>,
    /// Verzeichnis: the listing form and the join requests.
    directory: directory::Directory,
    /// Mitglieder: the search, sort and filters, and how members joined.
    members: members::Members,
    /// Sicherheit, and who Mitglieder marks for a blocked word.
    safety: safety::Safety,
    /// Vorlagen: the server's template link.
    template: template::Template,
    /// Statistik (GEL-288).
    stats: stats::Stats,
    /// Audit-Log: the entries read so far and the filters.
    audit: audit::Audit,
    /// Gemeldete Nachrichten (GEL-136).
    flags: flags::Flags,
}

impl State {
    /// Whether a form with its own "Speichern", of the sections the page
    /// `shows`, holds something unsaved: each such form has its line here.
    /// Leaving the settings then asks first (GEL-134).
    fn unsaved(&self, shows: impl Fn(&str) -> bool, detail: &ServerDetail) -> bool {
        let name = self
            .name
            .as_ref()
            .is_some_and(|name| name.trim() != detail.server.name);
        let described = self
            .description
            .as_ref()
            .is_some_and(|text| text.trim() != detail.server.description);
        (shows("allgemein")
            && (name || described || self.welcome_text.unsaved() || self.accent.unsaved()))
            || (shows("einladungen") && self.join_approval.unsaved(&detail.server))
            || (shows("regeln") && self.rules.unsaved())
            || (shows("sicherheit") && self.safety.unsaved())
            || (shows("verzeichnis") && self.directory.unsaved(&detail.server))
    }
}

/// The key of the question before unsaved forms are left.
const LEAVE: &str = "server-settings-leave";

/// Asks "Änderungen verwerfen?" once the user wants to leave with something
/// unsaved, and goes there when they agree.
fn leave_question(ctx: &egui::Context, app: &mut AppCtx) {
    use gelabber_i18n::chat;
    let answer = controls::answer(ctx, LEAVE);
    if answer == Some(false) {
        app.nav.stay();
    } else if answer == Some(true) || (app.nav.leaving() && !app.nav.unsaved()) {
        if let Then::Preview { server, role } = app.nav.leave() {
            crate::screens::shell::preview::start(ctx, app, server, role);
        }
    } else if app.nav.leaving() && !controls::asking(ctx) {
        controls::ask(
            ctx,
            Confirm::danger(
                LEAVE,
                chat::discard_title(),
                Some(chat::discard_message()),
                chat::discard_confirm(),
            ),
        );
    }
}

/// Once per frame, after any page: the question is open only while the user
/// waits to leave. A save that ended or the app's own move leaves without
/// an answer.
pub(crate) fn settle_leave_question(ctx: &egui::Context, nav: &Nav) {
    if !nav.leaving() {
        controls::withdraw(ctx, LEAVE);
    }
}

/// How far below the anchor row a heading may sit and still count as
/// reached (web pages/sectionSpy.ts `SECTION_LINE`).
const SECTION_LINE: f32 = 32.0;

/// The last section whose heading (its top from the anchor row's bottom)
/// has reached the line; at the very end the last one (`currentSection`).
fn current_section(headings: &[(&'static str, f32)], at_end: bool) -> Option<&'static str> {
    if at_end {
        return headings.last().map(|(id, _)| *id);
    }
    let mut current = headings.first().map(|(id, _)| *id);
    for (id, top) in headings {
        if *top > SECTION_LINE {
            break;
        }
        current = Some(*id);
    }
    current
}

/// Where the page's scroll area stands.
#[derive(Clone, Copy)]
struct Scroll {
    offset: f32,
    view: f32,
    content: f32,
}

/// A click on an anchor link: its section, and the offset it left.
type Jump = (&'static str, f32);

/// The section to mark, and the jump that still holds (web
/// `sectionInView`). A jump keeps its section marked, even where the page
/// cannot bring that heading up to the line, until the reader scrolls on, or
/// until content loading above moves the heading away while the page could
/// scroll further.
fn section_in_view(
    headings: &[(&'static str, f32)],
    scroll: Scroll,
    jump: Option<Jump>,
) -> (Option<&'static str>, Option<Jump>) {
    if let Some((id, at)) = jump
        && (scroll.offset - at).abs() < 2.0
        && let Some(top) = headings.iter().find(|(h, _)| *h == id).map(|(_, t)| *t)
    {
        let bottomed = scroll.offset + scroll.view >= scroll.content - 2.0;
        if bottomed || (top > -SECTION_LINE && top <= SECTION_LINE) {
            return (Some(id), jump);
        }
    }
    let at_end = scroll.offset > 0.0 && scroll.offset + scroll.view >= scroll.content - 2.0;
    (current_section(headings, at_end), None)
}

/// The anchor row scrolls sideways where its links, `width` together, do
/// not fit in `nav`: the wheel over it moves it, and the link the keyboard
/// reaches comes into view.
fn nav_scroll(
    ui: &Ui,
    st: &mut State,
    nav: Rect,
    width: f32,
    links: &[(&'static str, Block, egui::Response)],
) {
    let most = (width - nav.width()).max(0.0);
    let before = st.nav_x;
    if ui.rect_contains_pointer(nav) && most > 0.0 {
        let delta = ui.input(|i| i.smooth_scroll_delta);
        let along = if delta.x != 0.0 { delta.x } else { delta.y };
        if along != 0.0 {
            st.nav_x -= along;
            ui.ctx()
                .input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
    }
    if let Some((_, _, focused)) = links.iter().find(|(_, _, r)| r.has_focus()) {
        let r = focused.rect;
        if r.left() < nav.left() + 8.0 {
            st.nav_x -= nav.left() + 8.0 - r.left();
        } else if r.right() > nav.right() - 8.0 {
            st.nav_x += r.right() - (nav.right() - 8.0);
        }
    }
    st.nav_x = st.nav_x.clamp(0.0, most);
    if st.nav_x != before {
        ui.ctx().request_repaint();
    }
}

/// Whether the reader scrolled, clicked or typed in this frame, or a screen
/// reader did for them.
fn acted(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::MouseWheel { .. }
                    | egui::Event::PointerButton { .. }
                    | egui::Event::Touch { .. }
                    | egui::Event::Key { .. }
                    | egui::Event::AccessKitActionRequest(_)
            )
        })
    })
}

/// The offset a jump to the heading at `y` (in the scroller's content)
/// leaves: 64px over it (`scroll-margin-top`), and no further than the page
/// scrolls, as `scrollBy` stops there; past the end egui would spring back.
fn jump_offset(y: f32, content: f32, view: f32) -> f32 {
    (y - 64.0).min(content - view).max(0.0)
}

/// The page's title: the server menu's entry that leads here (GEL-166,
/// channel_sidebar.rs), "Servereinstellungen" for who manages the server
/// and "Mitglieder" for everyone else.
fn title(server: &Server) -> &'static str {
    if server.can(Permission::ManageServer) {
        texts::title()
    } else {
        gelabber_i18n::shell::server_menu_members()
    }
}

/// Where [`open_role`] leaves the role to choose.
fn role_asked() -> Id {
    Id::unique("gelabber-server-settings-role")
}

/// Opens Server settings › Rollen of `server` with `role` chosen (`None`:
/// "Alle Mitglieder"), where "Beenden" of a preview goes back to
/// (GEL-110).
pub(crate) fn open_role(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, role: Option<Uuid>) {
    ctx.data_mut(|d| d.insert_temp(role_asked(), (server, role)));
    app.nav
        .navigate(&format!("/s/{server}/settings#server-settings-rollen"));
}

fn state(ctx: &egui::Context) -> Arc<Mutex<State>> {
    let id = Id::unique("gelabber-server-settings");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(State::default())))
            .clone()
    })
}

/// The server settings navigation in the sidebar column. The web shows the
/// server's channel sidebar there, which the shell draws; nothing here.
pub fn sidebar(_ui: &mut Ui, _app: &mut AppCtx, _server: Uuid) {}

/// The server settings page: header and body, drawn into `ui.max_rect()`.
pub fn page(ui: &mut Ui, app: &mut AppCtx, server: Uuid) {
    let ctx = ui.ctx().clone();
    ensure_workspace(app, &ctx);
    crate::screens::settings::apply_preferences(&ctx, app.client, None);
    app.client.open_server(server);
    let rect = ui.max_rect();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    let Some(detail) = detail else {
        let listed = app.client.with_state(|s| s.server(server).map(title));
        controls::header(ui, rect, listed.unwrap_or_else(texts::title), None);
        let failed = app
            .client
            .with_state(|s| matches!(s.op(&format!("server:{server}")), Some(OpState::Failed(_))));
        if failed {
            load_error(ui, app, rect, server);
        }
        if close::button(ui, rect) || close::escape(&ctx) {
            close::server_settings(&ctx, app, server);
        }
        return;
    };
    crate::screens::shell::first_steps::settings_opened(&ctx, app, &detail);
    controls::header(ui, rect, title(&detail.server), Some(&detail.server.name));
    let closing = close::button(ui, rect);
    let shared = state(&ctx);
    let mut s = shared.lock();
    if acted(&ctx) {
        s.from_address = None;
    }
    // Each visit starts afresh, as the web's page mounts: lists, drafts and
    // the clock the expiry texts count from. Another section's address on
    // the open page is no new visit: what is typed stays (GEL-134).
    let frame = ctx.cumulative_frame_nr();
    let fragment = &app.nav.location().fragment;
    let entered = s.server != Some(server) || s.shown_in + 1 < frame;
    if entered {
        // A dialog left open on the last visit goes with it.
        if let Some(open) = &s.inviting {
            crate::screens::shell::dialogs::close_invite(app.client, open);
        }
        *s = State {
            server: Some(server),
            opened_at: chrono::Utc::now().timestamp_millis() as f64,
            ..State::default()
        };
    }
    s.shown_in = frame;
    if s.fragment != *fragment {
        s.fragment.clone_from(fragment);
        s.from_address = anchor_named(fragment);
    }
    // A link followed again, such as the popup's to the requests to join
    // (GEL-146): the address already names the section.
    if let Some(id) = app.nav.take_part().as_deref().and_then(anchor_named) {
        s.from_address = Some(id);
    }
    // "Beenden" of a preview chose a role to come back to (GEL-110).
    if let Some(role) = ctx.data_mut(|d| d.remove_temp::<(Uuid, Option<Uuid>)>(role_asked()))
        && role.0 == server
    {
        s.roles.choose(role.1);
        s.from_address = Some("rollen");
    }
    let manage = detail.server.can(Permission::ManageServer);
    let moderate = detail.server.can(Permission::ModerateMembers);
    let owner = detail.server.role == Role::Owner;
    let directory = crate::screens::discover::answered(&ctx, app);
    let directory_on = directory == Some(true);
    let mut shown = sections(&detail.server, directory);
    // A preview of the server as a role (GEL-110) shows a member's
    // settings, which change nothing: no "Server verlassen".
    if app.client.with_state(|s| s.previewing(server)) {
        shown.retain(|id| *id != "gefahrenzone");
    }
    let shows = |id: &str| shown.contains(&id);
    let languages = if directory_on && shows("verzeichnis") {
        crate::screens::discover::languages(&ctx, app)
    } else {
        Vec::new()
    };
    poll_loads(
        ui,
        app,
        &mut s,
        &detail,
        shows("einladungen"),
        shows("sperren"),
    );
    // How members joined: for who sees the bans, the same right (GEL-166).
    members::poll_joins(app, &mut s.members, &detail, shows("sperren"));
    s.bots.poll(ui, app, server, shows("bots"));
    if shows("integrationen") {
        s.webhooks.poll(ui, app, server);
    }
    let mut banned = s.members.bulk.poll(ui, app, &detail);
    roles::confirm_answers(ui, app, &mut s.roles, &detail);
    roles::poll(ui, app, &mut s.roles, &detail);
    banned |= directory::poll_loads(
        ui,
        app,
        &mut s.directory,
        &detail,
        shows("verzeichnis"),
        owner && directory_on,
    );
    if banned && shows("sperren") {
        reload_bans(app, &mut s, server);
    }
    audit::poll_loads(app, &mut s.audit, server, shows("protokoll"));
    flags::poll_loads(ui, app, &mut s.flags, server, shows("gemeldet"));
    // The anchors that count something, with what a screen reader says:
    // the open requests, the open flags.
    type Said = fn(u64) -> String;
    let counts: [(&str, Option<u64>, Said); 2] = [
        (
            "verzeichnis",
            s.directory.pending(),
            texts::join_requests_count,
        ),
        ("gemeldet", s.flags.open(), texts::flags_count),
    ];
    let badge = |id: &str| {
        counts
            .iter()
            .find(|(b, ..)| *b == id)
            .and_then(|(_, n, said)| Some(((*n)?, *said)))
    };
    safety::poll_loads(ui, app, &mut s.safety, server, manage || moderate || owner);
    template::poll_loads(ui, app, &mut s.template, server, shows("vorlagen"));
    stats::poll_loads(app, &mut s.stats, server, shows("statistik"));

    // The anchor row: sticky at the top of the page's scroller, as the web's
    // `.server-settings-nav` in `.settings-scroll`, so a scroll offset, a
    // jump and a target scrolled to the middle land where the web's do. Its
    // links are the scroller's first widgets, for the Tab order and over its
    // drag area; they are painted after the body, with the section in view.
    let nav = Rect::from_min_size(
        pos2(rect.left(), rect.top() + 52.0),
        vec2(rect.width(), 49.0),
    );
    let ids: Vec<(&'static str, &'static str)> = SECTIONS
        .iter()
        .map(|(id, label)| (*id, label()))
        .filter(|(id, _)| shows(id))
        .collect();
    let body = Rect::from_min_max(nav.min, rect.max);
    if let Some(id) = s.from_address
        && s.anchors.contains_key(id)
    {
        s.scroll_to = Some(id);
    }
    let jump = s.scroll_to.take();
    let offset = jump
        .and_then(|id| s.anchors.get(id).copied())
        .map(|y| jump_offset(y, s.content_height, body.height()));
    // Under the scrollbar, which floats over the row as over the page.
    crate::gradient::paint_page(ui.painter(), nav);
    crate::widgets::rule_h(ui.painter(), c.border, nav.x_range(), nav.bottom() - 1.0);
    let st = &mut *s;
    let mut links = Vec::with_capacity(ids.len());
    let (_, scrolled) = controls::scroll(ui, body, ("server", server), offset, |ui| {
        let start = nav.left() + 32.0 - st.nav_x;
        let mut x = start;
        for (id, label) in &ids {
            let b = Block::single(ui, label, text::UI, c.muted);
            // A count in a badge, 6px after the label.
            let count = badge(id);
            let badge_w = count.map_or(0.0, |(n, _)| 6.0 + count_width(ui, n));
            let r = Rect::from_min_size(
                pos2(x, nav.top() + 8.0),
                vec2(b.width() + badge_w + 24.0, 32.0),
            );
            let wid = Id::unique(("gelabber-server-nav", *id));
            let response = ui.interact(r, wid, Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, *label));
            if let Some((n, said)) = count {
                ctx.accesskit_node_builder(wid, |node| node.set_description(said(n)));
            }
            if response.clicked() {
                st.scroll_to = Some(id);
            }
            x += response.rect.width() + 4.0;
            links.push((*id, b, response));
        }
        nav_scroll(ui, st, nav, x - 4.0 + 32.0 - start, &links);
        let width = ui.available_width().min(1040.0);
        // The roles editor is wider than the reading measure.
        let wide = (width - 80.0).max(0.0);
        let left = ui.cursor().min.x;
        let content_top = ui.cursor().min.y;
        ui.add_space(nav.height() + 32.0);
        let inner = Rect::from_min_size(
            pos2(left + 40.0, ui.cursor().min.y),
            vec2(wide.min(controls::MEASURE), f32::INFINITY),
        );
        let mut col = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        col.spacing_mut().item_spacing = egui::Vec2::ZERO;
        // Nothing shows or takes input under the anchor row.
        let under = Rect::from_min_max(
            pos2(f32::NEG_INFINITY, nav.bottom()),
            pos2(f32::INFINITY, f32::INFINITY),
        );
        col.set_clip_rect(col.clip_rect().intersect(under));
        let mut first = true;
        let mut section =
            |col: &mut Ui, id: &'static str, title: &str, hint: Option<&str>, st: &mut State| {
                if !first {
                    col.add_space(40.0);
                }
                first = false;
                st.anchors.insert(id, col.cursor().min.y - content_top);
                let w = col.available_width();
                controls::paragraph(col, title, text::TITLE, c.text, w);
                if let Some(h) = hint {
                    col.add_space(4.0);
                    let rect = controls::paragraph(col, h, text::BODY, c.muted, w);
                    // Read out, as the web's `<p>`: a section can be only
                    // its hint (Verzeichnis switched off, GEL-219).
                    let read = col.interact(
                        rect,
                        Id::unique(("server-settings-hint", id)),
                        Sense::hover(),
                    );
                    crate::widgets::announce(&read, egui::Role::Label, h);
                }
                col.add_space(14.0);
            };
        if shows("allgemein") {
            section(
                &mut col,
                "allgemein",
                texts::section_general(),
                Some(texts::general_hint()),
                st,
            );
            general(&mut col, app, st, &detail);
        }
        if shows("regeln") {
            let hint = Some(texts::rules_hint());
            section(&mut col, "regeln", servers::rules_label(), hint, st);
            st.rules.show(&mut col, app, &detail);
        }
        if shows("emojis") {
            let hint = if manage {
                texts::emoji_hint_manage()
            } else {
                texts::emoji_hint()
            };
            section(&mut col, "emojis", texts::section_emoji(), Some(hint), st);
            emoji::section(&mut col, app, &mut st.emoji, &detail);
        }
        if shows("rollen") {
            section(
                &mut col,
                "rollen",
                texts::section_roles(),
                Some(texts::roles_hint()),
                st,
            );
            roles::editor(&mut col, app, &mut st.roles, &detail, wide);
        }
        if shows("bots") {
            let hint = Some(texts::bots_hint());
            section(&mut col, "bots", texts::section_bots(), hint, st);
            if bots::section(&mut col, app, &mut st.bots, &mut st.roles, &detail) {
                st.scroll_to = Some("rollen");
            }
        }
        if shows("integrationen") {
            let hint = Some(texts::webhooks_hint());
            let title = texts::section_integrations();
            section(&mut col, "integrationen", title, hint, st);
            st.webhooks.section(&mut col, app, &detail);
        }
        if shows("einladungen") {
            section(
                &mut col,
                "einladungen",
                texts::section_invites(),
                Some(texts::invites_hint()),
                st,
            );
            invites(&mut col, app, st, &detail);
        }
        if shows("sicherheit") {
            section(&mut col, "sicherheit", texts::section_safety(), None, st);
            safety::section(&mut col, app, &mut st.safety, server);
        }
        if shows("vorlagen") {
            section(
                &mut col,
                "vorlagen",
                texts::section_template(),
                Some(texts::template_hint()),
                st,
            );
            template::section(&mut col, app, &mut st.template, server);
        }
        if shows("verzeichnis") {
            // Switched off by the operator: a note in place of the listing
            // (GEL-219). Requests from before still wait.
            let hint = if directory_on {
                owner.then(texts::directory_hint)
            } else {
                Some(texts::directory_off())
            };
            let title = texts::section_directory();
            section(&mut col, "verzeichnis", title, hint, st);
            let listing = owner && directory_on;
            let requests = directory::section(
                &mut col,
                app,
                &mut st.directory,
                &detail,
                &languages,
                listing,
            );
            st.anchors.insert(JOIN_REQUESTS, requests - content_top);
        }
        if shows("gemeldet") {
            section(&mut col, "gemeldet", texts::section_flags(), None, st);
            flags::section(&mut col, app, &mut st.flags, &detail);
        }
        if shows("statistik") {
            let hint = Some(texts::stats_hint());
            section(&mut col, "statistik", texts::section_stats(), hint, st);
            stats::section(&mut col, app, &mut st.stats, &detail);
        }
        let title = texts::members_title(detail.members.len());
        let hint = manage.then(texts::members_hint);
        section(&mut col, "mitglieder", &title, hint, st);
        members::section(&mut col, app, st, &detail);
        if shows("sperren") {
            section(
                &mut col,
                "sperren",
                texts::bans_title(),
                Some(texts::bans_hint()),
                st,
            );
            bans(&mut col, app, st, manage);
        }
        if shows("protokoll") {
            section(
                &mut col,
                "protokoll",
                texts::section_audit(),
                Some(texts::audit_hint()),
                st,
            );
            audit::section(&mut col, app, &mut st.audit, &detail);
        }
        // The owner's rows each say what they do (#519); members keep the
        // section's sentence.
        let hint = (!owner).then(texts::danger_member_hint);
        section(&mut col, "gefahrenzone", texts::section_danger(), hint, st);
        danger(&mut col, app, st, &detail);
        let used = col.min_rect();
        st.content_height = used.bottom() + 48.0 - content_top;
        ui.advance_cursor_after_rect(Rect::from_min_max(
            pos2(left, inner.top()),
            pos2(left + width, used.bottom() + 48.0),
        ));
    });

    // The section in view (web `useCurrentSection`).
    if let Some(id) = jump {
        st.jumped = Some((section_of(id), scrolled));
    }
    let tops: Vec<(&'static str, f32)> = ids
        .iter()
        .filter_map(|(id, _)| {
            st.anchors
                .get(id)
                .map(|y| (*id, y - scrolled - nav.height()))
        })
        .collect();
    let (current, held) = section_in_view(
        &tops,
        Scroll {
            offset: scrolled,
            view: body.height(),
            content: st.content_height,
        },
        st.jumped,
    );
    st.jumped = held;
    for (id, b, response) in &links {
        let r = response.rect;
        let on = current == Some(*id);
        if on {
            ctx.accesskit_node_builder(response.id, |node| {
                node.set_aria_current(egui::accesskit::AriaCurrent::Location);
            });
        }
        let hover = eased(
            &ctx,
            response.id,
            response.hovered(),
            Color32::TRANSPARENT,
            c.hover,
        );
        ui.painter()
            .rect_filled(r, corner(16.0), if on { c.selected } else { hover });
        if response.has_focus() && crate::widgets::keyboard_focus(&ctx) {
            crate::widgets::focus_ring(ui.painter(), r, 16.0, &theme);
        }
        b.paint_tinted(
            ui.painter(),
            pos2(r.left() + 12.0, r.center().y - b.height() / 2.0),
            Some(if on || response.hovered() {
                c.text
            } else {
                c.muted
            }),
        );
        if let Some((n, _)) = badge(id) {
            crate::widgets::count_badge(
                ui.painter(),
                ui,
                pos2(r.right() - 12.0, r.center().y + 9.0),
                n.min(u64::from(u32::MAX)) as u32,
                None,
            );
        }
        if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            ctx.request_repaint();
        }
    }

    if let Some(dialog) = &mut st.inviting
        && !crate::screens::shell::dialogs::invite_dialog(ui, app, dialog)
    {
        crate::screens::shell::dialogs::close_invite(app.client, dialog);
        st.inviting = None;
        reload_invites(app, st, server);
    }
    if let Some(dialog) = &mut st.transfer
        && !dialog.show(&ctx, app, &detail)
    {
        st.transfer = None;
    }
    if let Some(dialog) = &mut st.deleting {
        match dialog.show(&ctx, server, &detail.server.name, None) {
            typed_name::DeleteAnswer::Asking => {}
            typed_name::DeleteAnswer::Cancelled => st.deleting = None,
            typed_name::DeleteAnswer::Confirmed => {
                st.deleting = None;
                crate::screens::shell::leave_server(&ctx, app.client, server);
                app.client.delete_server(server);
                app.nav.replace("/");
                return;
            }
        }
    }
    if let Some(dialog) = &mut st.prune
        && !dialog.show(&ctx, app, server)
    {
        st.prune = None;
    }
    st.emoji.dialog(&ctx, app, server);
    st.bots.dialogs(&ctx, app, server);
    st.webhooks.dialogs(&ctx, app, &detail);
    template::dialog(&ctx, app, &mut st.template, server);
    st.members.bulk.dialog(&ctx, app, &detail);
    app.nav.set_unsaved(st.unsaved(shows, &detail));
    drop(s);
    if closing || close::escape(&ctx) {
        close::server_settings(&ctx, app, server);
    }
    leave_question(&ctx, app);
    controls::show_confirm(&ctx);
}

/// The width of a [`crate::widgets::count_badge`] showing `n`.
fn count_width(ui: &Ui, n: u64) -> f32 {
    let label = if n > 99 {
        "99+".to_owned()
    } else {
        n.to_string()
    };
    let style = TextStyle::new(11.0, 700.0, 1.0);
    (Block::single(ui, &label, style, Color32::WHITE).width() + 10.0).max(18.0)
}

/// Whether a copy can land anywhere: without a display server (Linux) there
/// is no clipboard, and egui would drop the text without a word.
fn clipboard_reachable() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some()
    } else {
        true
    }
}

fn load_error(ui: &mut Ui, app: &AppCtx, rect: Rect, server: Uuid) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let area = Rect::from_min_size(
        pos2(rect.left() + 24.0, rect.top() + 52.0 + 24.0),
        vec2(rect.width() - 48.0, 200.0),
    );
    controls::place(ui, UiBuilder::new().max_rect(area), |ui| {
        let msg = texts::load_failed();
        let block = Block::wrapped(ui, msg, text::BODY, c.text, area.width() - 30.0);
        let h = 20.0 + block.height() + 12.0 + 32.0;
        let r = Rect::from_min_size(area.min, vec2(area.width(), h));
        ui.painter().rect_filled(
            r,
            corner(theme.radius.sm),
            crate::theme::mix(c.panel, c.danger_bg, 0.18),
        );
        let bar = Rect::from_min_max(r.min, pos2(r.left() + 3.0, r.bottom()));
        ui.painter()
            .with_clip_rect(bar)
            .rect_filled(r, corner(theme.radius.sm), c.danger);
        block.paint(ui.painter(), pos2(r.left() + 15.0, r.top() + 10.0));
        let br = Rect::from_min_size(
            pos2(r.left() + 15.0, r.top() + 10.0 + block.height() + 12.0),
            vec2(200.0, 32.0),
        );
        controls::place(ui, UiBuilder::new().max_rect(br), |ui| {
            if ui.add(Button::new(common::try_again()).small()).clicked() {
                app.client.refresh_server(server);
            }
        });
    });
}

fn reload_invites(app: &AppCtx, s: &mut State, server: Uuid) {
    let http = app.client.http().clone();
    s.invites_load = Some(Pending::spawn(app.client, async move {
        http.invites(server).await
    }));
}

fn reload_bans(app: &AppCtx, s: &mut State, server: Uuid) {
    let http = app.client.http().clone();
    s.bans_load = Some(Pending::spawn(app.client, async move {
        http.bans(server).await
    }));
}

fn poll_loads(
    ui: &Ui,
    app: &mut AppCtx,
    s: &mut State,
    detail: &ServerDetail,
    invites: bool,
    bans: bool,
) {
    let id = detail.server.id;
    if invites && s.invites.is_none() && s.invites_load.is_none() {
        reload_invites(app, s, id);
    }
    if bans && s.bans.is_none() && s.bans_load.is_none() {
        reload_bans(app, s, id);
    }
    if let Some(r) = poll(&mut s.invites_load) {
        s.invites = Some(r);
    }
    if let Some(r) = poll(&mut s.bans_load) {
        s.bans = Some(r);
    }
    if let Some(r) = poll(&mut s.revoke) {
        match r {
            Ok(()) => s.invites_status.success(ui, texts::invites_revoked()),
            // useRevokeInvite: a toast, not the section's status.
            Err(e) => app
                .toasts
                .failure(texts::error_invite_not_revoked(), None, &e),
        }
        reload_invites(app, s, id);
    }
    if let Some(true) = controls::answer(ui.ctx(), &format!("revoke-all:{id}")) {
        let http = app.client.http().clone();
        s.bans_status.clear();
        s.revoke_all = Some(Pending::spawn(app.client, async move {
            http.revoke_all_invites(id).await
        }));
    }
    if let Some(r) = poll(&mut s.revoke_all) {
        match r {
            Ok(0) => s.bans_status.success(ui, texts::bans_revoke_all_none()),
            Ok(n) => s.bans_status.success(ui, texts::bans_revoked_all(n)),
            Err(e) => s.bans_status.error(
                ui,
                failure_message(&Failure::from_api(&e), chrono::Utc::now()),
            ),
        }
        if invites {
            reload_invites(app, s, id);
        }
    }
    if let Some(r) = poll(&mut s.unban) {
        if let Err(e) = r {
            app.toasts
                .failure(texts::error_member_not_unbanned(), None, &e);
        }
        reload_bans(app, s, id);
    }
    s.icon.poll(ui, app);
    s.banner.poll(ui, app);
    let key = format!("server_update:{id}");
    let st = app.client.with_state(|st| st.op(&key).cloned());
    match st {
        Some(OpState::Done) => {
            app.client.clear_op(key);
            if s.saving_name {
                s.saving_name = false;
                s.name = None;
                s.description = None;
                s.name_status.success(ui, common::saved());
            }
        }
        Some(OpState::Failed(e)) => {
            app.client.clear_op(key);
            if s.saving_name {
                s.saving_name = false;
                description::refused(
                    &mut s.name_errors,
                    &Failure::from_api(&e),
                    &["name", "description"],
                );
            }
        }
        _ => {}
    }
    // Kick and ban answers, then the server detail reloads by itself.
    if let Some(user) = s.target {
        if let Some((true, moderation)) =
            controls::answer_moderation(ui.ctx(), &format!("kick:{user}"))
        {
            app.client.kick(id, user, moderation.reason);
            s.target = None;
        } else if let Some((true, moderation)) =
            controls::answer_moderation(ui.ctx(), &format!("ban:{user}"))
        {
            // Not the client's op: a list fetched beside it raced the ban.
            let http = app.client.http().clone();
            let announce =
                app.client
                    .removal_notice(id, user, gelabber_i18n::servers::member_banned);
            s.ban = Some(Pending::spawn(app.client, async move {
                let delete = moderation.delete.unwrap_or_default();
                http.ban(id, user, Some(&moderation.reason), delete)
                    .await
                    .map(|()| announce())
            }));
            s.target = None;
        }
    }
    if let Some(r) = poll(&mut s.ban) {
        match r {
            Ok(()) => app.client.refresh_server(id),
            Err(e) => app
                .toasts
                .failure(texts::error_member_not_banned(), None, &e),
        }
        reload_bans(app, s, id);
    }
    let unbans: Vec<Uuid> = s
        .bans
        .as_ref()
        .and_then(|b| b.as_ref().ok())
        .map(|b| b.iter().map(|x| x.user_id).collect())
        .unwrap_or_default();
    for user in unbans {
        if let Some(true) = controls::answer(ui.ctx(), &format!("unban:{user}")) {
            let http = app.client.http().clone();
            s.unban = Some(Pending::spawn(app.client, async move {
                http.unban(id, user).await
            }));
        }
    }
    let codes: Vec<String> = s
        .invites
        .as_ref()
        .and_then(|b| b.as_ref().ok())
        .map(|b| b.iter().map(|x| x.code.clone()).collect())
        .unwrap_or_default();
    for code in codes {
        if let Some(true) = controls::answer(ui.ctx(), &format!("revoke:{code}")) {
            let http = app.client.http().clone();
            s.revoke = Some(Pending::spawn(app.client, async move {
                http.revoke_invite(&code).await
            }));
        }
    }
    if let Some(true) = controls::answer(ui.ctx(), &format!("leave-server:{id}")) {
        crate::screens::shell::leave_server(ui.ctx(), app.client, id);
        app.client.leave_server(id);
        app.nav.replace("/");
    }
}

fn general(ui: &mut Ui, app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let id = detail.server.id;
    controls::row(ui, 16.0, 64.0, |ui| {
        pictures::icon_tile(ui, app, detail);
        ui.spacing_mut().item_spacing.x = 8.0;
        s.icon.actions(ui, app, detail, Part::Icon);
    });
    ui.add_space(14.0);
    pictures::banner(ui, app, &mut s.banner, detail);
    controls::column(ui, 560.0, |ui| {
        let mut name = s.name.clone().unwrap_or_else(|| detail.server.name.clone());
        // Not the add-server dialog's "server-name", which can draw over it.
        let field = TextField::new(("server-settings", "server-name"), &mut name)
            .label(texts::general_name_label())
            .char_limit(100)
            .error(s.name_errors.field("name"))
            .show(ui);
        if field.response.changed() {
            s.name_errors.clear_field("name");
            s.name = Some(name.clone());
        }
        let mut patch = ServerPatch {
            name: (name.trim() != detail.server.name).then(|| name.clone()),
            ..Default::default()
        };
        ui.add_space(20.0);
        let saved = detail.server.description.as_str();
        let mut text = s.description.clone().unwrap_or_else(|| saved.to_owned());
        if description::field(
            ui,
            "server-description",
            &mut text,
            Some(texts::general_description_hint()),
            s.name_errors.field("description"),
        ) {
            s.name_errors.clear_field("description");
            s.description = Some(text.clone());
        }
        patch.description = (text.trim() != saved).then_some(text);
        ui.add_space(20.0);
        let dirty = patch != ServerPatch::default();
        form_error(ui, &s.name_errors);
        let pressed = form_actions::show(ui, dirty, s.saving_name, &mut s.name_status);
        if pressed.reset {
            s.name = None;
            s.description = None;
            s.name_errors = FormErrors::default();
        }
        if (field.submitted || pressed.save) && dirty && !s.saving_name {
            let v = name.trim();
            let code = if v.is_empty() {
                Some("required")
            } else if v.chars().count() > 100 {
                Some("too_long")
            } else {
                None
            };
            let mut fields: Vec<(&str, String)> = Vec::new();
            if let Some(code) = code {
                fields.push(("name", field_message("name", code)));
            }
            // Whether the directory needs one is the server's to say.
            let described = patch.description.as_deref();
            if let Some(code) = described.and_then(|text| description::validate(text, false)) {
                fields.push(("description", description::message(code).into()));
            }
            if fields.is_empty() {
                s.name_status.clear();
                s.saving_name = true;
                app.client.update_server(id, patch);
            } else {
                s.name_errors.set_fields(fields);
            }
        }
        // The web form has no form ref, so focus stays where it was.
        s.name_errors.focus = None;
        let saved = detail.welcome.as_ref().map_or("", |w| w.text.as_str());
        ui.add_space(crate::theme::space::S5);
        s.welcome_text
            .show(ui, app, detail, &server_text::WELCOME, saved);
        ui.add_space(crate::theme::space::S5);
        accent::show(ui, app, &mut s.accent, &detail.server);
        ui.add_space(crate::theme::space::S5);
        adult_server(ui, app, &detail.server);
        ui.add_space(crate::theme::space::S5);
        default_notifications(ui, app, s, &detail.server);
        afk_settings(ui, app, s, detail);
        welcome_settings(ui, app, s, detail);
    });
}

/// "18+-Server" (GEL-264), saved as it is switched; shown switched while
/// that is on its way.
fn adult_server(ui: &mut Ui, app: &mut AppCtx, server: &Server) {
    let op = format!("adult:{}", server.id);
    let saving = app
        .client
        .with_state(|st| matches!(st.op(&op), Some(OpState::Pending)));
    let mut on = server.adult != saving;
    let hint = Some(texts::adult_hint());
    let label = texts::adult_label();
    let disabled = saving || !server.can(Permission::ManageServer);
    if controls::switch_row_open(ui, "server-adult", label, hint, &mut on, disabled) {
        app.client.set_adult(server.id, on);
    }
}

/// Whether a line in a text channel says who joined, and which channel
/// (GEL-138), saved as they are picked.
fn welcome_settings(ui: &mut Ui, app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let server = &detail.server;
    let op = format!("system_channel:{}", server.id);
    let saving = app
        .client
        .with_state(|st| matches!(st.op(&op), Some(OpState::Pending)));
    if !saving {
        s.welcome_pick = None;
    }
    let current = s.welcome_pick.unwrap_or(server.system_channel_id);
    let channels = || {
        let all = detail.channels.iter();
        all.filter(|c| c.kind == ChannelKind::Text)
    };
    // Switched on, it starts with a channel that new members see.
    let first = channels()
        .find(|c| !c.limited)
        .or_else(|| channels().next())
        .map(|c| c.id);
    let editable = !saving && server.can(Permission::ManageServer);
    let hint = match first {
        Some(_) => texts::welcome_hint(),
        None => texts::welcome_no_channel(),
    };
    ui.add_space(crate::theme::space::S5);
    let mut on = current.is_some();
    let mut choice = current;
    let disabled = !editable || (current.is_none() && first.is_none());
    if controls::switch_row_open(
        ui,
        "welcome",
        texts::welcome_label(),
        Some(hint),
        &mut on,
        disabled,
    ) {
        choice = first.filter(|_| on);
    } else if let Some(id) = current {
        let chosen = channels().find(|c| c.id == id);
        let mut options = Vec::new();
        if chosen.is_none() {
            options.push((id.to_string(), texts::afk_hidden().to_owned()));
        }
        options.extend(channels().map(|c| (c.id.to_string(), c.name().to_owned())));
        let note = chosen
            .filter(|c| c.limited)
            .map(|_| texts::welcome_limited());
        let label = (texts::welcome_channel_label(), note);
        let mut picked = id.to_string();
        ui.add_enabled_ui(editable, |ui| {
            safety::labelled_select(ui, ("welcome", "channel"), label, &options, &mut picked)
        });
        choice = picked.parse().ok();
    }
    if choice != current {
        s.welcome_pick = Some(choice);
        app.client.set_system_channel(server.id, choice);
    }
}

/// Where idle members of voice channels go, and after how long (GEL-198),
/// saved as they are picked like the notification level.
fn afk_settings(ui: &mut Ui, app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let server = &detail.server;
    let op = format!("afk:{}", server.id);
    let saving = app
        .client
        .with_state(|st| matches!(st.op(&op), Some(OpState::Pending)));
    if !saving {
        s.afk_pick = None;
    }
    let (channel, time) = s
        .afk_pick
        .unwrap_or((server.afk_channel_id, server.afk_timeout_s));
    let mut channels = vec![(String::new(), texts::afk_none().to_owned())];
    let voice = detail
        .channels
        .iter()
        .filter(|c| c.kind == ChannelKind::Voice);
    if let Some(hidden) = channel.filter(|id| !voice.clone().any(|c| c.id == *id)) {
        channels.push((hidden.to_string(), texts::afk_hidden().to_owned()));
    }
    channels.extend(voice.map(|c| (c.id.to_string(), c.name().to_owned())));
    let editable = !saving && server.can(Permission::ManageServer);
    ui.add_space(crate::theme::space::S5);
    let mut picked = channel.map(|id| id.to_string()).unwrap_or_default();
    let label = (texts::afk_channel_label(), Some(texts::afk_channel_hint()));
    let changed = ui
        .add_enabled_ui(editable, |ui| {
            safety::labelled_select(ui, ("afk", "channel"), label, &channels, &mut picked)
        })
        .inner;
    if changed {
        let channel = picked.parse().ok();
        s.afk_pick = Some((channel, time));
        app.client.set_afk_channel(server.id, channel);
    }
    ui.add_space(crate::theme::space::S5);
    let times: Vec<(String, String)> = AFK_TIMES
        .iter()
        .map(|s| (s.to_string(), texts::afk_minutes(s / 60)))
        .collect();
    let mut picked = time.to_string();
    let label = (texts::afk_time_label(), None);
    let changed = ui
        .add_enabled_ui(editable && channel.is_some(), |ui| {
            safety::labelled_select(ui, ("afk", "time"), label, &times, &mut picked)
        })
        .inner;
    if let Some(time) = picked.parse().ok().filter(|_| changed) {
        s.afk_pick = Some((channel, time));
        app.client.set_afk_timeout(server.id, time);
    }
}

/// The level members without their own setting for this server get
/// (GEL-203), saved as it is picked; a failure is the toast of a server
/// that was not saved, and the saved level shows again.
fn default_notifications(ui: &mut Ui, app: &mut AppCtx, s: &mut State, server: &Server) {
    use gelabber_i18n::notifications as levels;
    let c = Theme::of(ui.ctx()).c;
    let op = format!("default_notify_level:{}", server.id);
    let saving = app
        .client
        .with_state(|st| matches!(st.op(&op), Some(OpState::Pending)));
    if !saving {
        s.notify_pick = None;
    }
    let shown = s.notify_pick.unwrap_or(server.default_notify_level);
    let line = crate::widgets::field::layout_unit(text::UI.line_px());
    controls::paint(
        ui,
        ui.cursor().min,
        texts::general_notify_label(),
        text::UI,
        c.text,
    );
    ui.add_space(line + crate::theme::space::S1_5);
    let w = ui.available_width();
    controls::paragraph(ui, texts::general_notify_hint(), text::META, c.muted, w);
    ui.add_space(crate::theme::space::S2);
    let disabled = saving || !server.can(Permission::ManageServer);
    let choices = [
        (NotificationLevel::All, levels::level_all()),
        (NotificationLevel::Mentions, levels::level_mentions()),
    ];
    for (i, (level, label)) in choices.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(crate::theme::space::S2);
        }
        // The notification dialog's card, as Beitritt in Verzeichnis.
        if crate::screens::shell::overlays::notify::radio_card(
            ui,
            label,
            None,
            shown == level,
            disabled,
        ) {
            s.notify_pick = Some(level);
            app.client.set_default_notify_level(server.id, level);
        }
    }
}

fn list_top(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    let top = ui.cursor().min;
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        top.x..=top.x + ui.available_width(),
        top.y,
    );
    ui.add_space(1.0);
}

fn row_frame(ui: &mut Ui) -> Rect {
    row_frame_of(ui, 56.0)
}

fn row_frame_of(ui: &mut Ui, height: f32) -> Rect {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        rect.x_range(),
        rect.bottom() - 1.0,
    );
    rect
}

fn hint(ui: &mut Ui, s: &str) {
    controls::hint(ui, s);
}

/// `"läuft in 6 Tagen ab"` (servers/inviteText.ts).
fn expiry(at: Option<&chrono::DateTime<chrono::Utc>>, now_ms: f64) -> String {
    let Some(at) = at else {
        return texts::expiry_never().into();
    };
    let left = at.timestamp_millis() as f64 - now_ms;
    if left <= 0.0 {
        return texts::expiry_expired().into();
    }
    let minutes = (left / 60_000.0).ceil() as i64;
    if minutes < 60 {
        return texts::expiry_in_minutes(minutes);
    }
    let hours = (minutes as f64 / 60.0).round() as i64;
    if hours < 48 {
        return texts::expiry_in_hours(hours);
    }
    let days = (hours as f64 / 24.0).round() as i64;
    texts::expiry_in_days(days)
}

/// The row's second line: "Jonas · erstellt am 01.12.2026 · 2/∞ benutzt ·
/// läuft nie ab".
fn invite_hint(invite: &Invite, now_ms: f64) -> String {
    let line = invite_line(invite, now_ms);
    let date = medium_date(invite.created_at);
    format!(
        "{} · {line}",
        texts::invites_created_by(&invite.creator_name, &date)
    )
}

/// `dateStyle: "medium"` in local time: "01.12.2026" / "1 Dec 2026".
pub(crate) fn medium_date(at: chrono::DateTime<chrono::Utc>) -> String {
    intl::format_date(&local_time(at), intl::DateStyle::Medium)
}

/// [`medium_date`] with the time: "01.12.2026, 14:30".
fn medium_date_time(at: chrono::DateTime<chrono::Utc>) -> String {
    format!(
        "{}, {}",
        medium_date(at),
        intl::format_time(&local_time(at))
    )
}

fn local_time(at: chrono::DateTime<chrono::Utc>) -> intl::DateTime {
    use chrono::{Datelike, Timelike};
    let local = at.with_timezone(&chrono::Local);
    intl::DateTime {
        year: local.year(),
        month: local.month(),
        day: local.day(),
        weekday: local.weekday().num_days_from_monday(),
        hour: local.hour(),
        minute: local.minute(),
    }
}

/// The roles a link gives (GEL-127) as chips, in list order.
fn link_role_chips(invite: &Invite, detail: &ServerDetail) -> Vec<(String, RoleColor)> {
    gelabber_client::rank::role_order(detail)
        .into_iter()
        .filter(|id| invite.role_ids.contains(id))
        .filter_map(|id| detail.role(id))
        .map(|role| (role.name.clone(), role.color))
        .collect()
}

/// "3/∞ benutzt · läuft in 6 Tagen ab" (servers/inviteText.ts `inviteLine`).
pub(crate) fn invite_line(invite: &Invite, now_ms: f64) -> String {
    texts::expiry_uses(
        &invite.uses.to_string(),
        &invite
            .max_uses
            .map(|m| m.to_string())
            .unwrap_or_else(|| "∞".into()),
        &expiry(invite.expires_at.as_ref(), now_ms),
    )
}

fn invites(ui: &mut Ui, app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let may_invite = app.client.with_state(|s| {
        s.server(detail.server.id)
            .unwrap_or(&detail.server)
            .may_invite()
    });
    if detail.server.role == Role::Owner {
        let width = ui.available_width().min(560.0);
        controls::column(ui, width, |ui| {
            join_approval::show(ui, app, &mut s.join_approval, &detail.server);
        });
        ui.add_space(crate::theme::space::S5);
    }
    controls::row(ui, 12.0, 36.0, |ui| {
        if may_invite && ui.add(Button::new(texts::invites_create())).clicked() {
            s.inviting = Some(Box::new(crate::screens::shell::dialogs::InviteState::new(
                detail.server.id,
                &detail.server.name,
            )));
        }
        if let Some((m, t)) = s.invites_status.current(ui) {
            ui.add(crate::widgets::InlineStatus::new(Some(&m), t));
        }
    });
    ui.add_space(14.0);
    match &s.invites {
        None => hint(ui, texts::invites_loading()),
        Some(Err(_)) => {
            hint(ui, texts::invites_load_failed());
            ui.add_space(8.0);
            if ui.add(Button::new(common::try_again()).small()).clicked() {
                reload_invites(app, s, detail.server.id);
            }
        }
        Some(Ok(list)) if list.is_empty() => hint(ui, texts::invites_empty()),
        Some(Ok(list)) => {
            let list = list.clone();
            let now = ui.input(|i| i.time);
            list_top(ui);
            // Actions right: Kopieren, Widerrufen.
            let revoke_w =
                Block::single(ui, texts::invites_revoke(), text::UI, c.text).width() + 26.0;
            let copy_w = Block::single(ui, common::copy(), text::UI, c.text).width() + 26.0 + 24.0;
            let actions_w = revoke_w + 8.0 + copy_w;
            // The text stops short of the buttons.
            let text_w = (ui.available_width() - 32.0 - 12.0 - 12.0 - actions_w).max(0.0);
            for inv in &list {
                let given = link_role_chips(inv, detail);
                let chips = roles::chip_lines(ui, &given, text_w);
                let chips_h = match chips.len() {
                    0 => 0.0,
                    n => 6.0 + roles::chip_lines_height(n),
                };
                let rect = row_frame_of(ui, 56.0 + chips_h);
                let code_style = TextStyle::new(13.0, 400.0, 1.5);
                let mono = Block::new(
                    ui,
                    {
                        let mut f = code_style.format(c.text);
                        f.font_id = egui::FontId::monospace(13.0);
                        egui::text::LayoutJob::single_section(inv.code.clone(), f)
                    },
                    code_style,
                );
                // The creator's avatar leads the row, as in the ban rows.
                let av = Rect::from_min_size(
                    pos2(rect.left(), rect.center().y - 16.5),
                    vec2(32.0, 32.0),
                );
                Avatar::new(Some(inv.created_by), &inv.creator_name)
                    .image(inv.creator_avatar_url.as_deref(), app.images)
                    .paint(ui, av);
                let left = av.right() + 12.0;
                let hb = crate::screens::shell::common::line(
                    ui,
                    &invite_hint(inv, s.opened_at),
                    controls::HINT,
                    c.muted,
                    text_w,
                );
                let total = mono.height() + 2.0 + hb.height();
                let y = rect.top() + (55.0 - total) / 2.0;
                mono.paint(ui.painter(), pos2(left, y));
                hb.paint(ui.painter(), pos2(left, y + mono.height() + 2.0));
                if inv.admits_directly && detail.server.join_approval {
                    let at = pos2(left + mono.width() + 8.0, y + mono.height() / 2.0 - 10.0);
                    let place = Rect::from_min_size(at, vec2(text_w, 20.0));
                    let said = texts::approval_admits_directly();
                    controls::place(ui, UiBuilder::new().max_rect(place), |ui| {
                        let badge = ui.add(crate::widgets::Badge::new(said));
                        crate::widgets::announce(&badge, egui::Role::Label, said);
                    });
                }
                for (i, line) in chips.iter().enumerate() {
                    let top = y + total + 6.0 + i as f32 * 32.0;
                    let id = Id::unique(("invite-role-chips", &inv.code));
                    roles::chip_line(ui, id, pos2(left, top), line);
                }
                let copied = s.copied.get(&inv.code).is_some_and(|t| now - t < 1.5);
                let copy_label = if copied {
                    common::copied()
                } else {
                    common::copy()
                };
                let actions = Rect::from_min_size(
                    pos2(rect.right() - actions_w, rect.center().y - 16.5),
                    vec2(actions_w, 32.0),
                );
                controls::place(
                    ui,
                    UiBuilder::new()
                        .max_rect(actions)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui
                            .add(
                                Button::new(copy_label)
                                    .small()
                                    .icon(if copied { Icon::Check } else { Icon::Copy })
                                    .width(copy_w),
                            )
                            .clicked()
                        {
                            if clipboard_reachable() {
                                ui.ctx().copy_text(app.client.http().invite_link(&inv.code));
                                s.copied.insert(inv.code.clone(), now);
                                s.invites_status.clear();
                            } else {
                                s.invites_status
                                    .error(ui, texts::invites_copy_failed(&inv.code));
                            }
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(1500));
                        }
                        if ui
                            .add(
                                Button::new(texts::invites_revoke())
                                    .small()
                                    .variant(ButtonVariant::DangerOutline),
                            )
                            .clicked()
                        {
                            controls::ask(
                                ui.ctx(),
                                Confirm::danger(
                                    &format!("revoke:{}", inv.code),
                                    texts::invites_revoke_title(),
                                    Some(texts::invites_revoke_message()),
                                    texts::invites_revoke(),
                                ),
                            );
                        }
                    },
                );
            }
        }
    }
}

/// The ban list; `manage` (`manage_server`) offers, while someone is
/// banned, to revoke every invite link (GEL-121).
fn bans(ui: &mut Ui, app: &mut AppCtx, s: &mut State, manage: bool) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let banned = s
        .bans
        .as_ref()
        .is_some_and(|b| b.as_ref().is_ok_and(|l| !l.is_empty()));
    if manage && banned {
        controls::row(ui, 12.0, 36.0, |ui| {
            let revoke = Button::new(texts::bans_revoke_all())
                .small()
                .variant(ButtonVariant::DangerOutline)
                .pending(s.revoke_all.is_some().then_some(texts::bans_revoke_all()));
            if ui.add(revoke).clicked()
                && let Some(server) = s.server
            {
                controls::ask(
                    ui.ctx(),
                    Confirm::danger(
                        &format!("revoke-all:{server}"),
                        texts::bans_revoke_all_title(),
                        Some(texts::bans_revoke_all_message()),
                        texts::invites_revoke(),
                    ),
                );
            }
            if let Some((m, t)) = s.bans_status.current(ui) {
                ui.add(crate::widgets::InlineStatus::new(Some(&m), t));
            }
        });
        ui.add_space(14.0);
    }
    match &s.bans {
        None => hint(ui, texts::bans_loading()),
        Some(Err(_)) => {
            hint(ui, texts::bans_load_failed());
            ui.add_space(8.0);
            if ui.add(Button::new(common::try_again()).small()).clicked()
                && let Some(id) = s.server
            {
                reload_bans(app, s, id);
            }
        }
        Some(Ok(list)) if list.is_empty() => hint(ui, texts::bans_empty()),
        Some(Ok(list)) => {
            let list = list.clone();
            list_top(ui);
            for b in &list {
                let rect = row_frame(ui);
                let av =
                    Rect::from_min_size(pos2(rect.left(), rect.top() + 11.5), vec2(32.0, 32.0));
                Avatar::new(Some(b.user_id), &b.name)
                    .image(b.avatar_url.as_deref(), app.images)
                    .presence(Some(Presence::Offline))
                    .paint(ui, av);
                let bw = Block::single(ui, texts::bans_unban(), text::UI, c.text).width() + 26.0;
                let left = av.right() + 12.0;
                let room = (rect.right() - bw - 12.0 - left).max(0.0);
                let nb = crate::screens::shell::common::line(ui, &b.name, text::UI, c.text, room);
                let about = ban_line(b);
                let hb =
                    crate::screens::shell::common::line(ui, &about, controls::HINT, c.muted, room);
                let y = rect.top() + (55.0 - (nb.height() + 2.0 + hb.height())) / 2.0;
                nb.paint(ui.painter(), pos2(left, y));
                let at = pos2(left, y + nb.height() + 2.0);
                hb.paint(ui.painter(), at);
                // A long reason is cut; hovered, the line shows all of it.
                let line = ui
                    .interact(
                        Rect::from_min_size(at, hb.size()),
                        Id::unique(("ban-line", b.user_id)),
                        Sense::hover(),
                    )
                    .on_hover_text(&about);
                line.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &about));
                let br = Rect::from_min_size(
                    pos2(rect.right() - bw, rect.center().y - 16.5),
                    vec2(bw, 32.0),
                );
                controls::place(ui, UiBuilder::new().max_rect(br), |ui| {
                    if ui.add(Button::new(texts::bans_unban()).small()).clicked() {
                        controls::ask(
                            ui.ctx(),
                            Confirm {
                                key: format!("unban:{}", b.user_id),
                                title: texts::bans_unban_title(&b.name),
                                message: Some(texts::bans_unban_message().into()),
                                label: texts::bans_unban().into(),
                                neutral: true,
                                moderation: None,
                            },
                        );
                    }
                });
            }
        }
    }
}

/// Under a banned account's name: when, by whom and why (GEL-118).
fn ban_line(ban: &gelabber_client::Ban) -> String {
    let by = match &ban.banned_by_name {
        Some(name) => texts::bans_banned_by(name),
        None => texts::bans_deleted_account().to_owned(),
    };
    let reason = ban.reason.as_deref().map(texts::bans_reason);
    [crate::rules::format_day(ban.banned_at), by]
        .into_iter()
        .chain(reason)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Gefahrenzone (web `DangerSection`): for the owner one list of two rows,
/// "Server übergeben" then "Server löschen"; for everyone else the
/// "Server verlassen" button under the section's sentence.
fn danger(ui: &mut Ui, _app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let name = &detail.server.name;
    if detail.server.role == Role::Owner {
        let theme = Theme::of(ui.ctx());
        // `.settings-action-list`: a hairline over the first row.
        let width = ui.available_width();
        crate::widgets::rule_h(
            ui.painter(),
            theme.c.border,
            ui.cursor().min.x..=ui.cursor().min.x + width,
            ui.cursor().min.y,
        );
        ui.add_space(1.0);
        let none = transfer::candidates(detail).is_empty();
        let hint = if none {
            texts::transfer_no_member()
        } else {
            texts::transfer_hint()
        };
        if controls::action_row(
            ui,
            texts::transfer_title(),
            hint,
            None,
            Some(controls::RowButton::new(texts::transfer_open()).disabled(none)),
        ) && !none
        {
            s.transfer = Some(transfer::Dialog::search());
        }
        if controls::action_row(
            ui,
            texts::danger_delete(),
            texts::danger_owner_hint(),
            None,
            Some(
                controls::RowButton::new(texts::danger_delete())
                    .variant(ButtonVariant::DangerOutline),
            ),
        ) {
            s.deleting = Some(typed_name::DeleteDialog::default());
        }
        return;
    }
    if ui
        .add(Button::new(texts::danger_leave()).variant(ButtonVariant::DangerOutline))
        .clicked()
    {
        controls::ask(
            ui.ctx(),
            Confirm::danger(
                &format!("leave-server:{}", detail.server.id),
                texts::danger_leave_title(name),
                None,
                texts::danger_leave_confirm(),
            ),
        );
    }
}

#[cfg(test)]
mod tests_moderation;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::{click, click_node, click_now, click_role, id_of};

    /// An invite row's second line (ServerSettingsPage.tsx `InviteRow`).
    fn jonas_link() -> Invite {
        serde_json::from_value(serde_json::json!({
            "code": "abcdefghjkmn", "server_id": Uuid::nil(), "created_by": Uuid::nil(),
            "created_at": "2026-12-01T12:00:00Z", "expires_at": null,
            "max_uses": null, "uses": 2,
            "creator_name": "Jonas", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
        }))
        .expect("invite")
    }

    #[test]
    fn invite_rows_name_creator_and_date() {
        let now = 1_000_000_000_000.0;
        assert_eq!(
            invite_hint(&jonas_link(), now),
            "Jonas · erstellt am 01.12.2026 · 2/∞ benutzt · läuft nie ab"
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            invite_hint(&jonas_link(), now),
            "Jonas · created on 1 Dec 2026 · 2/∞ used · never expires"
        );
    }

    /// GEL-127: a link's roles, in the list's order; a deleted one is gone.
    #[test]
    fn an_invite_row_shows_the_roles_the_link_gives() {
        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, Reply, STAMMGAESTE, launcher, wait_for_label, workspace,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("invite-row-roles");
        let api = FakeApi::start(true, |method, path, _| {
            if (method, path) != ("GET", format!("/servers/{HOME}/invites").as_str()) {
                return workspace(method, path);
            }
            let link = |code: &str, roles: serde_json::Value| {
                let mut link = serde_json::to_value(jonas_link()).expect("link");
                link["code"] = code.into();
                link["role_ids"] = roles;
                link
            };
            Some(Reply::json(serde_json::json!([
                link(
                    "mitrollenabc",
                    serde_json::json!([STAMMGAESTE, MODERATION, Uuid::nil()])
                ),
                link("ohnerollenab", serde_json::json!([])),
            ])))
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
        h.set_size(vec2(1280.0, 2400.0));
        wait_for_label(&mut h, "Neuen Link erstellen");
        click_role(&mut h, A11y::Link, "Einladungen");
        h.run_steps(4);
        let chips = |h: &egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            let top = h.get_by_label("Neuen Link erstellen").rect().bottom();
            h.query_all_by_label(name)
                .filter(|n| n.accesskit_node().role() == A11y::Label)
                .map(|n| n.rect())
                .filter(|r| r.top() > top)
                .collect::<Vec<_>>()
        };
        let (moderation, regulars) = (chips(&h, "Moderation"), chips(&h, "Stammgäste"));
        assert_eq!((moderation.len(), regulars.len()), (1, 1));
        assert!(moderation[0].right() < regulars[0].left());
    }

    #[test]
    fn invite_expiry_words_in_english() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let now = 1_000_000_000_000.0;
        let at = |ms: f64| chrono::DateTime::from_timestamp_millis((now + ms) as i64).unwrap();
        assert_eq!(expiry(None, now), "never expires");
        assert_eq!(expiry(Some(&at(-1.0)), now), "expired");
        assert_eq!(
            expiry(Some(&at(6.0 * 86_400_000.0)), now),
            "expires in 6 days"
        );
        assert_eq!(expiry(Some(&at(3_600_000.0)), now), "expires in 1 hour");
    }

    #[test]
    fn invite_expiry_words() {
        let now = 1_000_000_000_000.0;
        let at = |ms: f64| chrono::DateTime::from_timestamp_millis((now + ms) as i64).unwrap();
        assert_eq!(expiry(None, now), "läuft nie ab");
        assert_eq!(expiry(Some(&at(-1.0)), now), "abgelaufen");
        assert_eq!(
            expiry(Some(&at(6.0 * 86_400_000.0)), now),
            "läuft in 6 Tagen ab"
        );
        assert_eq!(
            expiry(Some(&at(30.0 * 60_000.0)), now),
            "läuft in 30 Minuten ab"
        );
        assert_eq!(expiry(Some(&at(3_600_000.0)), now), "läuft in 1 Stunde ab");
    }

    /// The cases of pages/sectionSpy.test.ts.
    #[test]
    fn the_section_in_view() {
        let at = |tops: &[f32]| -> Vec<(&'static str, f32)> {
            ["s0", "s1", "s2"]
                .into_iter()
                .zip(tops.iter().copied())
                .collect()
        };
        assert_eq!(
            current_section(&at(&[32.0, 400.0, 900.0]), false),
            Some("s0")
        );
        assert_eq!(
            current_section(&at(&[120.0, 400.0, 900.0]), false),
            Some("s0")
        );
        assert_eq!(
            current_section(&at(&[-500.0, 15.0, 600.0]), false),
            Some("s1")
        );
        assert_eq!(
            current_section(&at(&[-500.0, 33.0, 600.0]), false),
            Some("s0")
        );
        assert_eq!(
            current_section(&at(&[-900.0, -400.0, -2.0]), false),
            Some("s2")
        );
        assert_eq!(
            current_section(&at(&[-900.0, -100.0, 300.0]), true),
            Some("s2")
        );
        assert_eq!(current_section(&[], false), None);
        assert_eq!(current_section(&[], true), None);
    }

    /// The cases of pages/sectionSpy.test.ts "section in view".
    #[test]
    fn a_jump_holds_until_the_reader_scrolls_on() {
        let at = |tops: &[f32]| -> Vec<(&'static str, f32)> {
            ["s0", "s1", "s2"]
                .into_iter()
                .zip(tops.iter().copied())
                .collect()
        };
        let page = |offset: f32| Scroll {
            offset,
            view: 700.0,
            content: 2000.0,
        };
        // Without a jump the headings decide.
        assert_eq!(
            section_in_view(&at(&[15.0, 400.0, 900.0]), page(0.0), None),
            (Some("s0"), None)
        );
        // A short last-but-one section at the end keeps its jump.
        let jump = Some(("s1", 1300.0));
        let end = at(&[-900.0, 200.0, 400.0]);
        assert_eq!(
            section_in_view(&end, page(1300.0), jump),
            (Some("s1"), jump)
        );
        assert_eq!(section_in_view(&end, page(1300.0), None).0, Some("s2"));
        // A page too short to scroll keeps it too.
        let short = Scroll {
            offset: 0.0,
            view: 700.0,
            content: 700.0,
        };
        let jump = Some(("s1", 0.0));
        assert_eq!(
            section_in_view(&at(&[15.0, 300.0]), short, jump).0,
            Some("s1")
        );
        // Scrolling on drops it.
        let jump = Some(("s2", 600.0));
        assert_eq!(
            section_in_view(&at(&[-600.0, -300.0, 15.0]), page(601.0), jump).1,
            jump
        );
        assert_eq!(
            section_in_view(&at(&[-640.0, -340.0, -25.0]), page(640.0), jump),
            (Some("s2"), None)
        );
        assert_eq!(
            section_in_view(&at(&[-400.0, -100.0, 215.0]), page(400.0), jump),
            (Some("s1"), None)
        );
        // Content loading above pushes the heading away: dropped.
        assert_eq!(
            section_in_view(&at(&[-600.0, 0.0, 315.0]), page(600.0), jump),
            (Some("s1"), None)
        );
        // A section that is gone.
        assert_eq!(
            section_in_view(&at(&[15.0, 400.0]), page(0.0), Some(("s5", 0.0))).1,
            None
        );
    }

    /// A jump stops where the page ends, as the web's `scrollBy`.
    #[test]
    fn a_jump_goes_no_further_than_the_page() {
        assert_eq!(jump_offset(500.0, 2000.0, 748.0), 436.0);
        assert_eq!(jump_offset(1900.0, 2000.0, 748.0), 1252.0);
        assert_eq!(jump_offset(40.0, 2000.0, 748.0), 0.0);
        assert_eq!(jump_offset(500.0, 600.0, 748.0), 0.0);
    }

    /// The page scrolls as the web's `.settings-scroll` with its sticky
    /// anchor row: a jump to the last section ends at the page's end without
    /// springing back, and a target scrolled into view sits in the middle of
    /// header bottom and window bottom, as Playwright's does on the web.
    #[test]
    fn the_page_scrolls_as_the_web_scroller() {
        use crate::app::testkit::{FakeApi, HOME, click_section, launcher, wait_for_label};
        use egui::accesskit::{AriaCurrent, Role as A11y};
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-scroll");
        let api = FakeApi::start(
            true,
            with_jonas(std::sync::Arc::default(), std::sync::Arc::default()),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Aktionen für Jonas");
        click_section(&mut harness, "Gefahrenzone");
        harness.run_steps(2);
        let delete = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.get_by_role_and_label(A11y::Button, "Server löschen")
                .rect()
        };
        let landed = delete(&harness);
        harness.run_steps(30);
        assert_eq!(delete(&harness), landed, "the page sprang back");
        let current = harness.get_by_role_and_label(A11y::Link, "Gefahrenzone");
        assert_eq!(
            current.accesskit_node().aria_current(),
            Some(AriaCurrent::Location)
        );
        // The delete row (52px, its button in the middle) ends 48px over
        // the window's bottom.
        assert!(
            (landed.center().y + 26.0 + 48.0 - 800.0).abs() < 1.5,
            "{landed:?}"
        );

        click_section(&mut harness, "Allgemein");
        harness.run_steps(4);
        harness
            .get_by_role_and_label(A11y::Button, "Aktionen für Jonas")
            .scroll_to_me();
        harness.run_steps(4);
        let actions = harness
            .get_by_role_and_label(A11y::Button, "Aktionen für Jonas")
            .rect();
        assert!((actions.center().y - 426.0).abs() < 1.0, "{actions:?}");
    }

    /// "Server erstellen" over a server's settings: two name fields in one
    /// frame (debug builds panicked; release ones typed into both).
    #[test]
    fn the_add_server_dialog_over_the_settings_has_its_own_name_field() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("server-name-twice");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Servername");
        // The rail's placeholders give way to the server list and the button
        // moves up; the click waits for that.
        click_role(
            &mut harness,
            egui::accesskit::Role::Button,
            "Server hinzufügen",
        );
        wait_for_label(&mut harness, "Server erstellen");
        // The Rollen panel has a "Name" field too: the dialog adds one.
        let names = harness.query_all_by_label("Name").count();
        click(&mut harness, "Server erstellen");
        harness.run_steps(6);
        assert_eq!(harness.query_all_by_label("Name").count(), names + 1);
        harness.get_by_label("Servername");
    }

    const JONAS: &str = "00000000-0000-4000-8000-000000000042";

    /// Wohnzimmer with Jonas as a member; bans and invites as `banned` says.
    fn with_jonas(
        banned: std::sync::Arc<std::sync::atomic::AtomicBool>,
        invites: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static
    {
        use crate::app::testkit::{HOME, LENA, Reply, workspace};
        use serde_json::{Value, json};
        use std::sync::atomic::Ordering;
        move |method, path, body| {
            let base = format!("/servers/{HOME}");
            let is_banned = banned.load(Ordering::SeqCst);
            match method {
                "POST" if path == format!("{base}/ban") => {
                    assert!(body.contains(JONAS));
                    // The ban takes a moment, as a real one can.
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    banned.store(true, Ordering::SeqCst);
                    Some(Reply::json(Value::Null))
                }
                "GET" if path == format!("{base}/bans") => {
                    let list = if is_banned {
                        json!([{
                            "user_id": JONAS, "name": "Jonas", "avatar_url": null,
                            "banned_by": LENA, "banned_at": "2026-01-02T00:00:00Z"
                        }])
                    } else {
                        json!([])
                    };
                    Some(Reply::json(list))
                }
                "GET" if path == format!("{base}/invites") => {
                    invites.fetch_add(1, Ordering::SeqCst);
                    Some(Reply::json(json!([])))
                }
                // The owner holds every flag, moderate_members too.
                "GET" if path == "/servers" => {
                    let mut reply = workspace(method, path)?;
                    if let Some(perms) = reply.body[0]["permissions"].as_array_mut() {
                        perms.push(json!("moderate_members"));
                    }
                    Some(reply)
                }
                "GET" if path == base => {
                    let mut reply = workspace(method, path)?;
                    if let Some(perms) = reply.body["permissions"].as_array_mut() {
                        perms.push(json!("moderate_members"));
                    }
                    if !is_banned {
                        let jonas = json!({
                            "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                            "avatar_url": null,
                            "role_ids": [], "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                            "accent_color": null, "avatar_decoration": null, "role": "member"
                        });
                        if let Some(members) = reply.body["members"].as_array_mut() {
                            members.push(jonas);
                        }
                    }
                    Some(reply)
                }
                _ => workspace(method, path),
            }
        }
    }

    fn banned_users(ctx: &egui::Context) -> Option<Vec<Uuid>> {
        let shared = state(ctx);
        let s = shared.lock();
        s.bans
            .as_ref()
            .and_then(|b| b.as_ref().ok())
            .map(|b| b.iter().map(|x| x.user_id).collect())
    }

    /// A ban list row says when, by whom and why (GEL-118): a deleted
    /// issuer reads as one, and a ban without a reason names none.
    #[test]
    fn a_ban_row_says_when_by_whom_and_why() {
        use crate::app::testkit::{FakeApi, HOME, LENA, Reply, launcher, wait_for_label};
        use egui_kittest::kittest::Queryable;
        use serde_json::json;
        let _config = crate::platform::paths::testing::TempConfig::new("ban-rows");
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "GET" && path == format!("/servers/{HOME}/bans") {
                return Some(Reply::json(json!([
                    {
                        "user_id": JONAS, "name": "Jonas", "avatar_url": null,
                        "banned_by": LENA, "banned_by_name": "Lena",
                        "banned_at": "2026-01-02T12:00:00Z", "reason": "Spam im Chat"
                    },
                    {
                        "user_id": "00000000-0000-4000-8000-000000000043", "name": "Mia",
                        "avatar_url": null, "banned_by": null, "banned_by_name": null,
                        "banned_at": "2026-03-04T12:00:00Z", "reason": null
                    }
                ])));
            }
            inner(method, path, body)
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-mitglieder"),
        );
        wait_for_label(
            &mut harness,
            "2. Januar 2026 · Gesperrt von Lena · Grund: Spam im Chat",
        );
        harness.get_by_label("4. März 2026 · Gesperrt von einem gelöschten Konto");
    }

    /// The ban list is fetched after the ban, not beside it.
    #[test]
    fn a_ban_shows_in_the_ban_list() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
        let _config = crate::platform::paths::testing::TempConfig::new("ban-list");
        let banned = std::sync::Arc::default();
        let api = FakeApi::start(true, with_jonas(banned, std::sync::Arc::default()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Servername");
        wait_for(&mut harness, "the ban list", |h| {
            banned_users(&h.ctx).is_some_and(|b| b.is_empty())
        });
        let jonas: Uuid = JONAS.parse().unwrap();
        state(&harness.ctx).lock().target = Some(jonas);
        controls::answer_for_test(&harness.ctx, &format!("ban:{jonas}"), true);
        wait_for(&mut harness, "Jonas in the ban list", |h| {
            banned_users(&h.ctx).is_some_and(|b| b == [jonas])
        });
        wait_for_label(&mut harness, "Jonas wurde gesperrt");
    }

    /// Wohnzimmer with Jonas, who a kick or a prune of two removes.
    fn kickable(
        gone: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static
    {
        use crate::app::testkit::{HOME, Reply};
        use serde_json::{Value, json};
        use std::sync::atomic::Ordering;
        let jonas = with_jonas(gone.clone(), std::sync::Arc::default());
        move |method, path, body| {
            let base = format!("/servers/{HOME}");
            match method {
                "POST" if path == format!("{base}/kick") => {
                    gone.store(true, Ordering::SeqCst);
                    Some(Reply::json(Value::Null))
                }
                "GET" if path == format!("{base}/prune") => Some(Reply::json(json!({"count": 2}))),
                "POST" if path == format!("{base}/prune") => {
                    assert_eq!(
                        serde_json::from_str::<Value>(body).unwrap(),
                        json!({"days": 30, "roles": false})
                    );
                    gone.store(true, Ordering::SeqCst);
                    Some(Reply::json(json!({"count": 2})))
                }
                _ => jonas(method, path, body),
            }
        }
    }

    /// GEL-126: a kick names the member in a notice screen readers announce.
    #[test]
    fn a_kick_is_announced() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label};
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("kick-notice");
        let api = FakeApi::start(true, kickable(std::sync::Arc::default()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Servername");
        let jonas: Uuid = JONAS.parse().unwrap();
        state(&harness.ctx).lock().target = Some(jonas);
        controls::answer_for_test(&harness.ctx, &format!("kick:{jonas}"), true);
        wait_for_label(&mut harness, "Jonas wurde entfernt");
        let live = harness
            .query_by_label("Jonas wurde entfernt")
            .unwrap()
            .accesskit_node()
            .live();
        assert_eq!(live, egui::accesskit::Live::Polite);
    }

    /// GEL-126: the prune dialog says how many it removes, asks, then says
    /// how many it removed.
    #[test]
    fn a_prune_counts_asks_and_announces() {
        use crate::app::testkit::{FakeApi, HOME, click_role, launcher, wait_for_label};
        let _config = crate::platform::paths::testing::TempConfig::new("prune-dialog");
        let api = FakeApi::start(true, kickable(std::sync::Arc::default()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Servername");
        state(&harness.ctx).lock().prune = Some(prune::Dialog::default());
        wait_for_label(&mut harness, "Das entfernt 2 Mitglieder.");
        assert!(api.asked(&format!(
            "GET /api/servers/{HOME}/prune?days=30&roles=false"
        )));
        click_role(&mut harness, egui::accesskit::Role::Button, "Entfernen");
        wait_for_label(&mut harness, "2 Mitglieder entfernen?");
        controls::answer_for_test(&harness.ctx, "prune-members", true);
        wait_for_label(&mut harness, "2 Mitglieder entfernt");
        assert!(state(&harness.ctx).lock().prune.is_none());
    }

    /// GEL-842: once the removal runs, neither "Abbrechen" nor Esc closes
    /// the dialog: it would go on, and nothing would say how it ended.
    #[test]
    fn the_prune_dialog_stays_until_the_removal_answered() {
        use crate::app::testkit::{FakeApi, HOME, click_role, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("prune-pending");
        let (answer, held) = std::sync::mpsc::channel::<()>();
        let held = parking_lot::Mutex::new(held);
        let inner = kickable(std::sync::Arc::default());
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("POST", format!("/servers/{HOME}/prune").as_str()) {
                held.lock().recv().expect("the test lets it go");
            }
            inner(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Servername");
        state(&harness.ctx).lock().prune = Some(prune::Dialog::default());
        wait_for_label(&mut harness, "Das entfernt 2 Mitglieder.");
        click_role(&mut harness, A11y::Button, "Entfernen");
        wait_for_label(&mut harness, "2 Mitglieder entfernen?");
        controls::answer_for_test(&harness.ctx, "prune-members", true);
        wait_for(&mut harness, "the removal on its way", |_| {
            api.asked(&format!("POST /api/servers/{HOME}/prune"))
        });

        harness.key_press(egui::Key::Escape);
        harness.run_steps(3);
        assert!(state(&harness.ctx).lock().prune.is_some(), "Esc");
        harness
            .get_by_role_and_label(A11y::Button, "Abbrechen")
            .click();
        harness.run_steps(3);
        assert!(state(&harness.ctx).lock().prune.is_some(), "Abbrechen");

        answer.send(()).expect("the answer waits");
        wait_for_label(&mut harness, "2 Mitglieder entfernt");
        assert!(state(&harness.ctx).lock().prune.is_none());
    }

    /// The ban question takes an optional reason, which goes with the ban
    /// for the audit log (GEL-140), and how far back the member's messages
    /// are deleted, none unless chosen (GEL-118).
    #[test]
    fn a_ban_sends_the_reason_typed_and_the_messages_chosen() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("ban-reason");
        let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "POST" && path.ends_with("/ban") {
                log.lock().push(body.to_owned());
            }
            inner(method, path, body)
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-mitglieder"),
        );
        wait_for_label(&mut harness, "Aktionen für Jonas");
        click(&mut harness, "Aktionen für Jonas");
        click_role(&mut harness, A11y::Button, "Sperren");
        wait_for_label(&mut harness, "Jonas sperren?");
        let field = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_label("Grund (optional)")
                .find(|n| n.accesskit_node().role() == A11y::TextInput)
                .map(id_of)
        };
        click_node(&mut harness, "the reason", field);
        harness
            .query_all_by_label("Grund (optional)")
            .find(|n| n.accesskit_node().role() == A11y::TextInput)
            .expect("the reason")
            .type_text("Spam");
        harness.run_steps(2);
        // The role editor's permission of that name lies under the dialog.
        click_node(&mut harness, "the delete select", |h| {
            h.query_all_by_label("Nachrichten löschen")
                .last()
                .map(id_of)
        });
        click_role(&mut harness, A11y::ListBoxOption, "Letzte 24 Stunden");
        harness.run_steps(2);
        assert!(
            harness
                .query_by_role_and_label(A11y::ListBoxOption, "Keine")
                .is_none(),
            "the list closed"
        );
        click_role(&mut harness, A11y::Button, "Sperren");
        wait_for(&mut harness, "the ban", |_| !sent.lock().is_empty());
        let body: serde_json::Value = serde_json::from_str(&sent.lock()[0]).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "user_id": JONAS, "reason": "Spam", "delete_messages_seconds": 86400
            })
        );
    }

    /// GEL-113: from Jonas's menu a timeout of the length chosen goes to
    /// the server; while it runs, the menu offers to lift it.
    #[test]
    fn a_timeout_is_given_and_lifted_from_the_menu() {
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        use serde_json::json;
        let _config = crate::platform::paths::testing::TempConfig::new("timeout-menu");
        let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<(String, String)>::new()));
        let until = std::sync::Arc::new(parking_lot::Mutex::new(None::<String>));
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let (log, end) = (sent.clone(), until.clone());
        let api = FakeApi::start(true, move |method, path, body| {
            let timeout = format!("/servers/{HOME}/members/{JONAS}/timeout");
            match (method, path) {
                ("GET", "/auth/session") => {
                    return Some(Reply::json(json!({
                        "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                        "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                ("PUT", p) if p == timeout => {
                    log.lock().push((method.to_owned(), body.to_owned()));
                    let at = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
                    *end.lock() = Some(at.clone());
                    return Some(Reply::json(json!({"timeout_until": at})));
                }
                ("DELETE", p) if p == timeout => {
                    log.lock().push((method.to_owned(), body.to_owned()));
                    *end.lock() = None;
                    return Some(Reply::status(204, serde_json::Value::Null));
                }
                _ => {}
            }
            let mut reply = inner(method, path, body)?;
            if let Some(members) = reply.body["members"].as_array_mut() {
                for m in members.iter_mut().filter(|m| m["user_id"] == JONAS) {
                    m["timeout_until"] = json!(*end.lock());
                }
            }
            Some(reply)
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-mitglieder"),
        );
        wait_for_label(&mut harness, "Aktionen für Jonas");
        click(&mut harness, "Aktionen für Jonas");
        wait_for_label(&mut harness, "Auszeit …");
        assert!(harness.query_by_label("Auszeit aufheben").is_none());
        click_role(&mut harness, A11y::Button, "Auszeit …");
        wait_for_label(&mut harness, "Auszeit für Jonas");
        click_role(&mut harness, A11y::RadioButton, "1 Stunde");
        click_role(&mut harness, A11y::Button, "Auszeit geben");
        wait_for(&mut harness, "the timeout", |_| !sent.lock().is_empty());
        assert_eq!(sent.lock()[0].0, "PUT");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&sent.lock()[0].1).unwrap(),
            json!({"seconds": 3600})
        );
        // The detail read again has its end: the menu offers to lift it.
        let client = harness.state_mut().app().expect("app").client().clone();
        wait_for(&mut harness, "the end in the detail", |_| {
            client.with_state(|s| {
                s.detail(HOME.parse().unwrap()).is_some_and(|d| {
                    d.members
                        .iter()
                        .any(|m| m.user_id.to_string() == JONAS && m.timeout_until.is_some())
                })
            })
        });
        click(&mut harness, "Aktionen für Jonas");
        wait_for_label(&mut harness, "Auszeit aufheben");
        click_role(&mut harness, A11y::Button, "Auszeit aufheben");
        wait_for(&mut harness, "the lift", |_| sent.lock().len() == 2);
        assert_eq!(sent.lock()[1].0, "DELETE");
    }

    /// GEL-91: Jonas's menu offers to reset the nickname he has in the
    /// server, which goes to the server and leaves his account's name.
    #[test]
    fn a_nickname_is_reset_from_the_menu() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        use serde_json::json;
        let _config = crate::platform::paths::testing::TempConfig::new("nickname-reset-menu");
        let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path)
                == (
                    "DELETE",
                    &*format!("/servers/{HOME}/members/{JONAS}/nickname"),
                )
            {
                log.lock().push(path.to_owned());
                return Some(crate::app::testkit::Reply::status(
                    204,
                    serde_json::Value::Null,
                ));
            }
            let mut reply = inner(method, path, body)?;
            if let Some(members) = reply.body["members"].as_array_mut() {
                for m in members.iter_mut().filter(|m| m["user_id"] == JONAS) {
                    m["nickname"] = json!(if log.lock().is_empty() {
                        Some("Jo")
                    } else {
                        None
                    });
                }
            }
            Some(reply)
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-mitglieder"),
        );
        wait_for_label(&mut harness, "Aktionen für Jonas");
        click(&mut harness, "Aktionen für Jonas");
        wait_for_label(&mut harness, "Spitznamen zurücksetzen");
        click_role(&mut harness, A11y::Button, "Spitznamen zurücksetzen");
        wait_for(&mut harness, "the reset", |_| sent.lock().len() == 1);
        let client = harness.state_mut().app().expect("app").client().clone();
        wait_for(&mut harness, "no nickname in the detail", |_| {
            client.with_state(|s| {
                s.detail(HOME.parse().unwrap()).is_some_and(|d| {
                    d.members
                        .iter()
                        .any(|m| m.user_id.to_string() == JONAS && m.nickname.is_none())
                })
            })
        });
        click(&mut harness, "Aktionen für Jonas");
        wait_for_label(&mut harness, "Auszeit …");
        assert!(harness.query_by_label("Spitznamen zurücksetzen").is_none());
    }

    /// Back on the page, the invites are fetched again.
    #[test]
    fn a_new_visit_loads_the_lists_again() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
        use std::sync::atomic::Ordering;
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-visit");
        let invites = std::sync::Arc::<std::sync::atomic::AtomicUsize>::default();
        let api = FakeApi::start(true, with_jonas(std::sync::Arc::default(), invites.clone()));
        let page = format!("/s/{HOME}/settings");
        let mut harness = launcher(&api, &page);
        wait_for_label(&mut harness, "Servername");
        wait_for(&mut harness, "the invites", |_| {
            invites.load(Ordering::SeqCst) == 1
        });
        let app = harness.state_mut().app().expect("app");
        app.navigate(&format!("/s/{HOME}"));
        harness.run_steps(4);
        let app = harness.state_mut().app().expect("app");
        app.navigate(&page);
        wait_for(&mut harness, "the invites again", |_| {
            invites.load(Ordering::SeqCst) == 2
        });
    }

    /// Wohnzimmer with Jonas and its gateway: Lena created it, Jonas came with
    /// abc123, and Kai, once `kai` is set, through a join request. `asked`
    /// counts the joins asked for.
    fn with_joins(
        asked: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        kai: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> crate::app::testkit::FakeApi {
        use crate::app::testkit::{FakeApi, HOME, LENA, Reply};
        use serde_json::json;
        use std::sync::atomic::Ordering;
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
            ("GET", p) if p == format!("/servers/{HOME}/members/joins") => {
                asked.fetch_add(1, Ordering::SeqCst);
                let mut list = vec![
                    json!({"user_id": LENA, "via": "created",
                           "invite_code": null, "invited_by": null}),
                    json!({"user_id": JONAS, "via": "invite", "invite_code": "abc123",
                           "invited_by": {"id": LENA, "name": "Lena"}}),
                ];
                if kai.load(Ordering::SeqCst) {
                    list.push(json!({"user_id": KAI, "via": "request",
                                     "invite_code": null, "invited_by": null}));
                }
                Some(Reply::json(json!(list)))
            }
            // Fetched again after the join, Kai is listed.
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut reply = inner(method, path, body)?;
                if kai.load(Ordering::SeqCst)
                    && let Some(members) = reply.body["members"].as_array_mut()
                {
                    members.push(kai_member());
                }
                Some(reply)
            }
            _ => inner(method, path, body),
        })
    }

    /// Kai's member row, as the join event and the server's detail carry it.
    fn kai_member() -> serde_json::Value {
        serde_json::json!({
            "user_id": KAI, "name": "Kai", "username": "kai", "deactivated": false, "bot": false,
            "avatar_url": null,
            "joined_at": "2026-11-17T10:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null,
            "role": "member", "role_ids": []
        })
    }

    /// A moderator sees on each row how the member joined, and the page asks
    /// again once someone joins (GEL-166).
    #[test]
    fn moderators_see_how_members_joined_and_follow_a_join() {
        use crate::app::testkit::{
            EPOCH, HOME, launcher, wait_for, wait_for_label, wait_until_idle,
        };
        use egui_kittest::kittest::{NodeT, Queryable};
        use std::sync::atomic::Ordering;
        let _config = crate::platform::paths::testing::TempConfig::new("member-joins");
        let asked = std::sync::Arc::<std::sync::atomic::AtomicUsize>::default();
        let kai = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
        let api = with_joins(asked.clone(), kai.clone());
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Einladung abc123 von Lena");
        wait_for_label(&mut harness, "Hat den Server erstellt");
        // Each row's join date, with its exact time for who asks.
        let dates: Vec<Option<String>> = harness
            .query_all(egui_kittest::kittest::By::new().label_contains("Beigetreten am"))
            .map(|n| n.accesskit_node().description().map(|d| d.to_string()))
            .collect();
        assert_eq!(dates.len(), 2, "{dates:?}");
        assert!(
            dates
                .iter()
                .all(|d| d.as_ref().is_some_and(|d| d.contains(" um "))),
            "{dates:?}"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // A moderator may prune too (GEL-126).
        assert!(
            harness
                .query_by_label("Inaktive Mitglieder entfernen…")
                .is_some()
        );
        wait_for(&mut harness, "the server's topic", |_| {
            api.gateway.subscribed(HOME, None)
        });
        // A read of the server from before the join, answered after it, would
        // take Kai off the list again and ask once more.
        wait_until_idle(&mut harness);
        kai.store(true, Ordering::SeqCst);
        api.gateway.push(serde_json::json!({
            "op": "e", "t": "c", "s": HOME, "n": 1, "ep": EPOCH, "i": KAI,
            "d": {"k": "j", "member": kai_member()}
        }));
        wait_for_label(&mut harness, "Beitrittsanfrage");
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    /// "Neuen Link erstellen" opens the shell's invite dialog: it asks for
    /// the own links first and revokes the unused link it made on closing.
    #[test]
    fn the_settings_open_the_shared_invite_dialog() {
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
        use serde_json::{Value, json};
        let _config = crate::platform::paths::testing::TempConfig::new("settings-invite");
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let api = FakeApi::start(true, move |method, path, body| {
            let base = format!("/servers/{HOME}/invites");
            if method == "GET" && path == format!("{base}/mine") {
                return Some(Reply::json(json!([])));
            }
            if method == "POST" && path == base {
                return Some(Reply::json(json!({
                    "code": "ausdemmenue2", "server_id": HOME, "created_by": HOME,
                    "created_at": "2026-01-01T00:00:00Z",
                    "expires_at": "2026-01-08T00:00:00Z",
                    "max_uses": null, "uses": 0,
                    "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
                })));
            }
            if method == "DELETE" && path.starts_with("/invites/") {
                return Some(Reply::json(Value::Null));
            }
            inner(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neuen Link erstellen");
        {
            use egui_kittest::kittest::Queryable;
            harness.get_by_label("Neuen Link erstellen").scroll_to_me();
        }
        harness.run_steps(4);
        click(&mut harness, "Neuen Link erstellen");
        wait_for(&mut harness, "the lookup and the new link", |_| {
            api.saw(&format!("GET /servers/{HOME}/invites/mine"))
                && api.saw(&format!("POST /servers/{HOME}/invites"))
        });
        crate::app::testkit::wait_until_idle(&mut harness);
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the revoke", |_| {
            api.saw("DELETE /invites/ausdemmenue2")
        });
    }

    /// The role writes the fake server saw: method, path and body.
    type Log = std::sync::Arc<parking_lot::Mutex<Vec<(String, String, String)>>>;

    /// Wohnzimmer with Jonas, answering the role routes and logging them.
    fn with_roles(
        log: Log,
    ) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static
    {
        use crate::app::testkit::{HOME, Reply, roles};
        use serde_json::{Value, json};
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        move |method, path, body| {
            let member_roles = format!("/servers/{HOME}/members/{JONAS}/roles");
            let order = format!("/servers/{HOME}/roles/order");
            if path.starts_with("/roles/") || path == member_roles || path == order {
                log.lock().push((method.into(), path.into(), body.into()));
                let sent: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                return Some(match method {
                    // The roles in the order sent, numbered afresh.
                    "PUT" if path == order => {
                        let all = roles();
                        let list: Vec<Value> = sent["role_ids"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .filter_map(|(i, id)| {
                                let mut role =
                                    all.as_array()?.iter().find(|x| x["id"] == *id)?.clone();
                                role["position"] = json!(i);
                                Some(role)
                            })
                            .collect();
                        Reply::json(Value::Array(list))
                    }
                    "PUT" => Reply::json(json!({"user_id": JONAS, "role_ids": sent["role_ids"]})),
                    // Mitglieder: the holders are the ones added.
                    "POST" => {
                        let role = path
                            .trim_start_matches("/roles/")
                            .trim_end_matches("/members");
                        Reply::json(json!({"role_id": role, "user_ids": sent["add"]}))
                    }
                    "PATCH" => {
                        let id = path.trim_start_matches("/roles/");
                        let mut role = roles()
                            .as_array()
                            .and_then(|r| r.iter().find(|x| x["id"] == id).cloned())
                            .unwrap_or(Value::Null);
                        if let (Some(role), Some(patch)) = (role.as_object_mut(), sent.as_object())
                        {
                            role.extend(patch.clone());
                        }
                        Reply::json(role)
                    }
                    _ => Reply::json(Value::Null),
                });
            }
            inner(method, path, body)
        }
    }

    fn logged(log: &Log, method: &str, path: &str) -> Vec<String> {
        log.lock()
            .iter()
            .filter(|(m, p, _)| m == method && p == path)
            .map(|(_, _, b)| b.clone())
            .collect()
    }

    /// The Rollen list (Inhaber, the custom roles, Alle Mitglieder), the
    /// first custom role's panel, a switch that saves, and a delete.
    #[test]
    fn the_roles_editor_saves_and_deletes() {
        use crate::app::testkit::{FakeApi, HOME, MODERATION, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("roles-editor");
        let log = Log::default();
        let api = FakeApi::start(true, with_roles(log.clone()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        for name in ["Inhaber", "Moderation", "Stammgäste", "Alle Mitglieder"] {
            harness.get_by_role_and_label(A11y::Button, name);
        }
        // Moderation's panel: its name, the delete, the ten switches.
        harness.get_by_role_and_label(A11y::Button, "Rolle löschen");
        harness.get_by_label("Name");
        harness
            .query_all_by_label("Server verwalten")
            .next()
            .expect("Server verwalten")
            .scroll_to_me();
        harness.run_steps(4);
        click_node(&mut harness, "Server verwalten", |h| {
            h.query_all_by_label("Server verwalten").next().map(id_of)
        });
        let path = format!("/roles/{MODERATION}");
        wait_for(&mut harness, "the switch saved", |_| {
            !logged(&log, "PATCH", &path).is_empty()
        });
        let sent: serde_json::Value =
            serde_json::from_str(&logged(&log, "PATCH", &path)[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({"permissions": [
                "manage_server", "moderate_members", "manage_messages", "mention_everyone"
            ]})
        );
        controls::answer_for_test(&harness.ctx, &format!("delete-role:{MODERATION}"), true);
        wait_for(&mut harness, "the delete", |_| {
            !logged(&log, "DELETE", &path).is_empty()
        });
        // The owner's panel: no delete, every switch on and fixed.
        harness
            .get_by_role_and_label(A11y::Button, "Inhaber")
            .scroll_to_me();
        harness.run_steps(4);
        click_role(&mut harness, A11y::Button, "Inhaber");
        wait_for(&mut harness, "the owner's panel", |h| {
            h.query_by_label("Rolle löschen").is_none()
        });
        use egui_kittest::kittest::NodeT;
        for label in ["Administrator", "Server verwalten"] {
            let switch = harness.query_all_by_label(label).next().expect(label);
            assert!(switch.accesskit_node().is_disabled(), "{label}");
        }
    }

    /// GEL-82: a role's colour turns into a gradient that starts with the
    /// palette's next colour, whose swatches then pick another; an icon
    /// comes from the emoji picker and goes with "Symbol entfernen". Each
    /// change sends the role's whole look.
    #[test]
    fn a_role_takes_a_gradient_and_an_icon() {
        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, click_last, launcher, wait_for, wait_for_label,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("roles-look");
        let log = Log::default();
        let roles_api = with_roles(log.clone());
        let path = format!("/roles/{MODERATION}");
        // The stand-in keeps Moderation's look as the server does: `""`
        // clears, and the server's detail has it from then on.
        let kept = std::sync::Arc::new(parking_lot::Mutex::new(serde_json::Map::new()));
        let api = FakeApi::start(true, {
            let path = path.clone();
            move |method, at, body| {
                let mut reply = roles_api(method, at, body)?;
                if (method, at) == ("PATCH", path.as_str()) {
                    let sent: serde_json::Value = serde_json::from_str(body).ok()?;
                    for (key, value) in sent.as_object()? {
                        let value = match value.as_str() {
                            Some("") => serde_json::Value::Null,
                            _ => value.clone(),
                        };
                        kept.lock().insert(key.clone(), value);
                    }
                    reply.body.as_object_mut()?.extend(kept.lock().clone());
                } else if (method, at) == ("GET", &format!("/servers/{HOME}")) {
                    let role = reply.body["roles"][0].as_object_mut()?;
                    role.extend(kept.lock().clone());
                }
                Some(reply)
            }
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        let sent = |n: usize| -> Option<serde_json::Value> {
            let all = logged(&log, "PATCH", &path);
            all.get(n).map(|body| serde_json::from_str(body).unwrap())
        };
        let look = |color2: &str, icon: &str| serde_json::json!({"color": "blue", "color2": color2, "icon": icon});
        let violets = |h: &egui_kittest::Harness<'_, _>| {
            h.query_all_by_role_and_label(A11y::RadioButton, "Violett")
                .count()
        };
        assert_eq!(violets(&harness), 1, "one colour: its swatches alone");
        click_role(&mut harness, A11y::RadioButton, "Verlauf");
        wait_for(&mut harness, "the gradient sent", |_| sent(0).is_some());
        assert_eq!(sent(0), Some(look("green", "")));
        wait_for(&mut harness, "the second colour's swatches", |h| {
            violets(h) == 2
        });
        // The second colour's swatches come after the first colour's.
        click_last(&mut harness, A11y::RadioButton, "Violett");
        wait_for(&mut harness, "the second colour sent", |_| {
            sent(1).is_some()
        });
        assert_eq!(sent(1), Some(look("violet", "")));

        click_role(&mut harness, A11y::Button, "Symbol wählen");
        wait_for(&mut harness, "the picker", |h| {
            h.query_by_role_and_label(A11y::Button, "grinsendes Gesicht")
                .is_some()
        });
        click_role(&mut harness, A11y::Button, "grinsendes Gesicht");
        wait_for(&mut harness, "the icon sent", |_| sent(2).is_some());
        assert_eq!(sent(2), Some(look("violet", "😀")));
        click_role(&mut harness, A11y::Button, "Symbol entfernen");
        wait_for(&mut harness, "the icon gone", |_| sent(3).is_some());
        assert_eq!(sent(3), Some(look("violet", "")));

        click_role(&mut harness, A11y::RadioButton, "Einfarbig");
        wait_for(&mut harness, "one colour sent", |_| sent(4).is_some());
        assert_eq!(sent(4), Some(look("", "")));
        wait_for(&mut harness, "the second colour gone", |h| violets(h) == 1);
    }

    /// "Administrator" shows on every panel but "Alle Mitglieder". Switching it on asks first: cancelled it stays off,
    /// confirmed it saves with the role's own flags, and every other switch
    /// shows on and fixed as included (GEL-319).
    #[test]
    fn the_owner_switches_administrator_on_after_asking() {
        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, click_last, launcher, wait_for, wait_for_label,
        };
        use egui::accesskit::{Role as A11y, Toggled};
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("roles-administrator");
        let log = Log::default();
        let roles_api = with_roles(log.clone());
        // The server of this version: no notice about its age covers the page.
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(crate::app::testkit::Reply::json(serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                    "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            roles_api(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        let switch = |h: &egui_kittest::Harness<'_, _>, label: &str| {
            let node = h.query_all_by_label(label).next().expect(label);
            let node = node.accesskit_node();
            (node.toggled(), node.is_disabled())
        };
        // Moderation's panel has it, off; "Alle Mitglieder"'s does not.
        assert_eq!(
            switch(&harness, "Administrator"),
            (Some(Toggled::False), false)
        );
        click_role(&mut harness, A11y::Button, "Alle Mitglieder");
        wait_for(&mut harness, "the base panel", |h| {
            h.query_by_label("Rolle löschen").is_none()
        });
        assert!(harness.query_all_by_label("Administrator").next().is_none());
        assert!(
            harness
                .query_all_by_label("Server verwalten")
                .next()
                .is_some()
        );

        click_role(&mut harness, A11y::Button, "Moderation");
        let title = "„Moderation“ zum Administrator machen?";
        let ask = |h: &mut egui_kittest::Harness<'_, _>| {
            click_node(h, "Administrator", |h| {
                h.query_all_by_label("Administrator").next().map(id_of)
            });
            wait_for_label(h, title);
        };
        // The switch is below the window.
        wait_for(&mut harness, "the role's panel", |h| {
            h.query_all_by_label("Administrator").next().is_some()
        });
        harness
            .query_all_by_label("Administrator")
            .next()
            .expect("the switch")
            .scroll_to_me();
        harness.run_steps(4);
        ask(&mut harness);
        click_last(&mut harness, A11y::Button, "Abbrechen");
        wait_for(&mut harness, "the question gone", |h| {
            h.query_by_label(title).is_none()
        });
        let path = format!("/roles/{MODERATION}");
        assert!(logged(&log, "PATCH", &path).is_empty(), "nothing sent");
        assert_eq!(switch(&harness, "Administrator").0, Some(Toggled::False));

        ask(&mut harness);
        click_last(&mut harness, A11y::Button, "Administrator geben");
        wait_for(&mut harness, "the switch saved", |_| {
            !logged(&log, "PATCH", &path).is_empty()
        });
        let sent: serde_json::Value =
            serde_json::from_str(&logged(&log, "PATCH", &path)[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({"permissions": [
                "administrator", "moderate_members", "manage_messages", "mention_everyone"
            ]})
        );
        wait_for(&mut harness, "the included notes", |h| {
            h.query_all_by_label("in „Administrator“ enthalten").count() == 18
        });
        assert_eq!(
            switch(&harness, "Administrator"),
            (Some(Toggled::True), false)
        );
        for other in [
            "Kanäle sehen",
            "Server verwalten",
            "Kanäle verwalten",
            "Sprechen",
            "Kamera",
            "Sprachaktivität",
            "Live gehen",
        ] {
            assert_eq!(
                switch(&harness, other),
                (Some(Toggled::True), true),
                "{other}"
            );
        }
    }

    /// "Rückgängig" shows next to "Gespeichert." after a switch, and a
    /// click on it sends the switch back; then it is gone (GEL-325). The
    /// name field says when it saves.
    #[test]
    fn undo_beside_saved_sends_the_switch_back() {
        use crate::app::testkit::{FakeApi, HOME, MODERATION, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("roles-undo");
        let log = Log::default();
        let api = FakeApi::start(true, with_roles(log.clone()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        wait_for(&mut harness, "the name field's hint", |h| {
            use egui_kittest::kittest::NodeT;
            h.query_by_label("Name")
                .and_then(|n| n.accesskit_node().description())
                .is_some_and(|d| d == "Speichert mit Enter oder wenn du das Feld verlässt.")
        });
        // Administrator (GEL-319) adds a row above: bring the switch into view.
        harness
            .query_all_by_label("Kanäle verwalten")
            .next()
            .expect("the switch")
            .scroll_to_me();
        harness.run_steps(4);
        click_node(&mut harness, "Kanäle verwalten", |h| {
            h.query_all_by_label("Kanäle verwalten").next().map(id_of)
        });
        let path = format!("/roles/{MODERATION}");
        wait_for_label(&mut harness, "Rückgängig");
        harness
            .get_by_role_and_label(A11y::Button, "Rückgängig")
            .scroll_to_me();
        harness.run_steps(4);
        click_role(&mut harness, A11y::Button, "Rückgängig");
        wait_for(&mut harness, "the switch sent back", |_| {
            logged(&log, "PATCH", &path).len() == 2
        });
        let back: serde_json::Value =
            serde_json::from_str(&logged(&log, "PATCH", &path)[1]).unwrap();
        assert_eq!(
            back,
            serde_json::json!({"permissions": [
                "moderate_members", "manage_messages", "mention_everyone"
            ]})
        );
        crate::app::testkit::wait_until_idle(&mut harness);
        wait_for_label(&mut harness, "Gespeichert.");
        assert!(harness.query_by_label("Rückgängig").is_none());
    }

    /// Two quick switches on one role: each write settles from its own
    /// answer, so the second one's failure is said and not "Gespeichert.".
    /// The second is refused by what it asks for (manage_channels) and
    /// answered only after the first: the two requests are on their way at
    /// once and could reach the stand-in in either order (GEL-408).
    #[test]
    fn a_failed_second_switch_is_not_saved() {
        use crate::app::testkit::wait_for_label;
        use crate::app::testkit::{FakeApi, HOME, MODERATION, Reply, launcher, wait_for};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("roles-second-fails");
        use std::sync::atomic::{AtomicBool, Ordering};
        let log = Log::default();
        let inner = with_roles(log.clone());
        let failed = log.clone();
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let held = release.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "PATCH" && path.starts_with("/roles/") && body.contains("manage_channels")
            {
                failed
                    .lock()
                    .push((method.into(), path.into(), body.into()));
                while !held.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                return Some(Reply::error(403, "forbidden"));
            }
            inner(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        // Administrator (GEL-319) adds a row above: bring the switch into view.
        harness
            .query_all_by_label("Kanäle verwalten")
            .next()
            .expect("the switch")
            .scroll_to_me();
        harness.run_steps(4);
        click_node(&mut harness, "Server verwalten", |h| {
            h.query_all_by_label("Server verwalten").next().map(id_of)
        });
        // The second while the first is on its way.
        click_now(&mut harness, "Kanäle verwalten", |h| {
            h.query_all_by_label("Kanäle verwalten").next().map(id_of)
        });
        let path = format!("/roles/{MODERATION}");
        wait_for(&mut harness, "both writes", |_| {
            logged(&log, "PATCH", &path).len() == 2
        });
        // The first answered, the second held: then the refusal. (This shows
        // the stand-in answered the first; the client may take it after the
        // refusal, an order the panel's own tests in roles.rs cover too.)
        wait_for(&mut harness, "the first answer", |_| api.answering() == 1);
        release.store(true, Ordering::SeqCst);
        wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
        // Both answers taken, in whichever order the client did.
        crate::app::testkit::wait_until_idle(&mut harness);
        // The newer write sends the whole list, the older change too: what
        // the panel's order tests in roles.rs take for granted.
        let refused = logged(&log, "PATCH", &path)
            .into_iter()
            .find(|body| body.contains("manage_channels"))
            .expect("the second write");
        assert!(refused.contains("manage_server"), "{refused}");
        // The refused switch shows the server's value again.
        use egui_kittest::kittest::NodeT;
        let channels = harness
            .query_all_by_label("Kanäle verwalten")
            .next()
            .and_then(|n| n.accesskit_node().toggled());
        assert_eq!(channels, Some(egui::accesskit::Toggled::False));
    }

    /// The same two switches with the answers the other way round: the
    /// second is refused while the first is still on its way. The first's
    /// success then says nothing of the second: "Nicht gespeichert" stays
    /// and the refused switch shows the server's value (GEL-408).
    #[test]
    fn a_refused_second_switch_is_not_saved_by_the_first_answer() {
        use crate::app::testkit::wait_for_label;
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        use std::sync::atomic::{AtomicBool, Ordering};
        let _config = crate::platform::paths::testing::TempConfig::new("roles-refused-first");
        let log = Log::default();
        let inner = with_roles(log.clone());
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let held = release.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "PATCH" && path.starts_with("/roles/") {
                if body.contains("manage_channels") {
                    return Some(Reply::error(403, "forbidden"));
                }
                while !held.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            inner(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        // Administrator (GEL-319) adds a row above: bring the switch into view.
        harness
            .query_all_by_label("Kanäle verwalten")
            .next()
            .expect("the switch")
            .scroll_to_me();
        harness.run_steps(4);
        click_node(&mut harness, "Server verwalten", |h| {
            h.query_all_by_label("Server verwalten").next().map(id_of)
        });
        click_now(&mut harness, "Kanäle verwalten", |h| {
            h.query_all_by_label("Kanäle verwalten").next().map(id_of)
        });
        // The refusal answered and shown, the first held: then the first.
        wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
        wait_for(&mut harness, "the first held", |_| api.answering() == 1);
        release.store(true, Ordering::SeqCst);
        crate::app::testkit::wait_until_idle(&mut harness);
        assert!(
            harness
                .query_by_label("Nicht gespeichert – erneut versuchen")
                .is_some()
        );
        assert!(harness.query_by_label("Gespeichert.").is_none());
        // The refused switch shows the server's value again; the stand-in
        // has no gateway to bring the first write's role.
        let channels = harness
            .query_all_by_label("Kanäle verwalten")
            .next()
            .and_then(|n| n.accesskit_node().toggled());
        assert_eq!(channels, Some(egui::accesskit::Toggled::False));
    }

    /// The owner moves a role up in the list: the whole new order goes
    /// to the server, highest first (GEL-317).
    #[test]
    fn the_owner_moves_a_role_up() {
        use crate::app::testkit::{
            FakeApi, HOME, MODERATION, STAMMGAESTE, launcher, wait_for, wait_for_label,
        };
        use egui::accesskit::Role as A11y;
        let _config = crate::platform::paths::testing::TempConfig::new("role-order");
        let log = Log::default();
        let api = FakeApi::start(true, with_roles(log.clone()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        click_role(&mut harness, A11y::Button, "„Stammgäste“ nach oben");
        let path = format!("/servers/{HOME}/roles/order");
        wait_for(&mut harness, "the order sent", |_| {
            !logged(&log, "PUT", &path).is_empty()
        });
        let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({"role_ids": [STAMMGAESTE, MODERATION]})
        );
    }

    /// Lena moderates Jonas's server through Moderation, which also
    /// manages it: she reaches only what ranks below Moderation. Kai holds
    /// Moderation too, Mia no role (GEL-317).
    #[test]
    fn a_moderator_reaches_only_what_ranks_below() {
        use crate::app::testkit::{FakeApi, HOME, MODERATION, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        use serde_json::json;
        let _config = crate::platform::paths::testing::TempConfig::new("role-ranks");
        let inner = with_roles(Log::default());
        let rights = json!([
            "manage_server",
            "moderate_members",
            "manage_messages",
            "mention_everyone"
        ]);
        let api = FakeApi::start(true, move |method, path, body| {
            let mut reply = inner(method, path, body)?;
            let server = if path == "/servers" {
                &mut reply.body[0]
            } else if path == format!("/servers/{HOME}") {
                &mut reply.body
            } else {
                return Some(reply);
            };
            server["owner_id"] = json!(JONAS);
            server["role"] = json!("member");
            server["permissions"] = rights.clone();
            if let Some(roles) = server["roles"].as_array_mut() {
                roles[0]["permissions"] = rights.clone();
            }
            if let Some(members) = server["members"].as_array_mut() {
                let lena = members[0].clone();
                members.clear();
                for (id, name, role, ids) in [
                    (
                        crate::app::testkit::LENA,
                        "Lena",
                        "member",
                        json!([MODERATION]),
                    ),
                    (JONAS, "Jonas", "owner", json!([])),
                    (
                        "00000000-0000-4000-8000-000000000043",
                        "Kai",
                        "member",
                        json!([MODERATION]),
                    ),
                    (
                        "00000000-0000-4000-8000-000000000044",
                        "Mia",
                        "member",
                        json!([]),
                    ),
                ] {
                    let mut m = lena.clone();
                    m["user_id"] = json!(id);
                    m["name"] = json!(name);
                    m["role"] = json!(role);
                    m["role_ids"] = ids;
                    members.push(m);
                }
            }
            Some(reply)
        });
        let members = format!("/s/{HOME}/settings#server-settings-mitglieder");
        let mut harness = launcher(&api, &members);
        wait_for_label(&mut harness, "Aktionen für Mia");
        for (name, below) in [
            ("Jonas", false),
            ("Kai", false),
            ("Lena", false),
            ("Mia", true),
        ] {
            click(&mut harness, &format!("Aktionen für {name}"));
            wait_for_label(&mut harness, &format!("Nachrichten von {name}"));
            for action in ["Auszeit …", "Vom Server entfernen", "Sperren"] {
                let offered = harness
                    .query_by_role_and_label(A11y::Button, action)
                    .is_some();
                assert_eq!(offered, below, "{action}: {name}");
            }
            harness.key_press(egui::Key::Escape);
            wait_for(&mut harness, "the menu to close", |h| {
                h.query_by_label(&format!("Nachrichten von {name}"))
                    .is_none()
            });
        }
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        // No row Lena may move: Stammgäste is last, and over it is her own.
        assert!(harness.query_by_label("„Stammgäste“ nach oben").is_none());
        click_role(&mut harness, A11y::Button, "Moderation");
        wait_for_label(
            &mut harness,
            "Diese Rolle steht nicht unter deiner höchsten Rolle. Nur Inhaber und höhere Rollen können sie ändern.",
        );
        let delete = harness.get_by_role_and_label(A11y::Button, "Rolle löschen");
        assert!(delete.accesskit_node().is_disabled());
        click_role(&mut harness, A11y::Button, "Stammgäste");
        crate::app::testkit::wait_for(&mut harness, "the notes", |h| {
            h.query_all_by_label("Hast du selbst nicht")
                .next()
                .is_some()
        });
        let disabled = |h: &egui_kittest::Harness<'_, _>, label: &str| {
            h.query_all_by_label(label)
                .next()
                .expect(label)
                .accesskit_node()
                .is_disabled()
        };
        assert!(disabled(&harness, "Kanäle verwalten"), "not held");
        assert!(!disabled(&harness, "Mitglieder moderieren"), "held");
        // Only the owner switches "Administrator" (GEL-319).
        assert!(disabled(&harness, "Administrator"), "the owner's alone");
        assert!(
            harness
                .query_all_by_label("Nur der Inhaber")
                .next()
                .is_some()
        );
    }

    /// The "+" on a member row lists the roles; a checkbox saves the
    /// member's roles at once and the list stays open.
    #[test]
    fn the_role_picker_saves_a_members_roles() {
        use crate::app::testkit::{FakeApi, HOME, STAMMGAESTE, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("role-picker");
        let log = Log::default();
        let api = FakeApi::start(true, with_roles(log.clone()));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        harness.set_size(egui::vec2(1600.0, 800.0));
        wait_for_label(&mut harness, "Rollen für Jonas");
        click_role(&mut harness, A11y::Link, "Mitglieder");
        harness.run_steps(4);
        click(&mut harness, "Rollen für Jonas");
        wait_for_label(&mut harness, "Rollen verwalten");
        click_role(&mut harness, A11y::CheckBox, "Stammgäste");
        let path = format!("/servers/{HOME}/members/{JONAS}/roles");
        wait_for(&mut harness, "the roles saved", |_| {
            !logged(&log, "PUT", &path).is_empty()
        });
        let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
        assert_eq!(sent, serde_json::json!({"role_ids": [STAMMGAESTE]}));
        harness.run_steps(4);
        click(&mut harness, "Rollen verwalten");
        harness.run_steps(4);
        assert!(harness.query_by_label("Rollen verwalten").is_none());
    }

    const KAI: &str = "00000000-0000-4000-8000-000000000043";
    const MIA: &str = "00000000-0000-4000-8000-000000000044";

    /// Who holds which role at the stand-in, by user: the roles it answers
    /// in the server's members.
    type Held = std::sync::Arc<parking_lot::Mutex<HashMap<String, Vec<String>>>>;

    /// Wohnzimmer with Jonas, Kai and Mia, whose roles are `held`'s; `POST
    /// /roles/{id}/members` changes them and answers the holders, logged.
    /// `adjust` changes the server's detail and list entry last.
    fn with_members(
        log: Log,
        held: Held,
        adjust: impl Fn(&mut serde_json::Value) + Send + Sync + 'static,
    ) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static
    {
        use crate::app::testkit::{HOME, Reply};
        use serde_json::{Value, json};
        let inner = with_roles(Log::default());
        move |method, path, body| {
            if method == "POST" && path.starts_with("/roles/") && path.ends_with("/members") {
                log.lock().push((method.into(), path.into(), body.into()));
                let role = path
                    .trim_start_matches("/roles/")
                    .trim_end_matches("/members");
                let sent: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                let ids = |key: &str| -> Vec<String> {
                    sent[key]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                };
                let mut held = held.lock();
                for user in ids("add") {
                    let roles = held.entry(user).or_default();
                    if !roles.iter().any(|r| r == role) {
                        roles.push(role.to_owned());
                    }
                }
                for user in ids("remove") {
                    held.entry(user).or_default().retain(|r| r != role);
                }
                let mut holders: Vec<&String> = held
                    .iter()
                    .filter(|(_, roles)| roles.iter().any(|r| r == role))
                    .map(|(user, _)| user)
                    .collect();
                holders.sort();
                return Some(Reply::json(json!({"role_id": role, "user_ids": holders})));
            }
            let mut reply = inner(method, path, body)?;
            if path == "/servers" {
                adjust(&mut reply.body[0]);
            } else if path == format!("/servers/{HOME}") {
                if let Some(members) = reply.body["members"].as_array_mut() {
                    let jonas = members[1].clone();
                    for (id, name) in [(KAI, "Kai"), (MIA, "Mia")] {
                        let mut m = jonas.clone();
                        m["user_id"] = json!(id);
                        m["name"] = json!(name);
                        members.push(m);
                    }
                    let held = held.lock();
                    for m in members.iter_mut() {
                        let user = m["user_id"].as_str().unwrap_or_default().to_owned();
                        m["role_ids"] = json!(held.get(&user).cloned().unwrap_or_default());
                    }
                }
                adjust(&mut reply.body);
            }
            Some(reply)
        }
    }

    /// The custom role's Mitglieder tab (GEL-88): the members it offers
    /// are chosen together and added in one write; a holder's remove sends
    /// one write of its own.
    #[test]
    fn the_members_tab_adds_several_at_once_and_removes_one() {
        use crate::app::testkit::{FakeApi, HOME, MODERATION, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("role-members");
        let log = Log::default();
        let api = FakeApi::start(true, with_members(log.clone(), Held::default(), |_| {}));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        click_role(&mut harness, A11y::RadioButton, "Mitglieder (0)");
        wait_for_label(&mut harness, "Noch niemand hat diese Rolle.");
        click_role(&mut harness, A11y::Button, "Mitglieder hinzufügen");
        // The owner is never offered; the search narrows the list.
        wait_for(&mut harness, "the members offered", |h| {
            h.query_by_role_and_label(A11y::CheckBox, "Kai").is_some()
        });
        assert!(
            harness
                .query_by_role_and_label(A11y::CheckBox, "Lena")
                .is_none()
        );
        // The list's own search, not the member list's (GEL-166) of the
        // same name.
        let own = crate::widgets::field::field_id((
            "role-add-search",
            MODERATION.parse::<Uuid>().unwrap(),
        ))
        .accesskit_id();
        let search = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_label("Mitglieder suchen")
                .map(id_of)
                .find(|id| *id == own)
        };
        click_node(&mut harness, "the search", search);
        harness
            .query_all_by_label("Mitglieder suchen")
            .find(|n| id_of(*n) == own)
            .expect("the search")
            .type_text("a");
        harness.run_steps(2);
        // Jonas, Kai and Mia hold an "a"; nobody holds an "x".
        click_role(&mut harness, A11y::CheckBox, "Jonas");
        click_role(&mut harness, A11y::CheckBox, "Mia");
        click_role(&mut harness, A11y::Button, "2 hinzufügen");
        let path = format!("/roles/{MODERATION}/members");
        wait_for(&mut harness, "the write", |_| {
            !logged(&log, "POST", &path).is_empty()
        });
        let sent: serde_json::Value =
            serde_json::from_str(&logged(&log, "POST", &path)[0]).unwrap();
        assert_eq!(sent, serde_json::json!({"add": [JONAS, MIA], "remove": []}));
        wait_for_label(&mut harness, "Mitglieder (2)");
        click_role(&mut harness, A11y::Button, "Mia entfernen");
        wait_for(&mut harness, "the removal", |_| {
            logged(&log, "POST", &path).len() == 2
        });
        let sent: serde_json::Value =
            serde_json::from_str(&logged(&log, "POST", &path)[1]).unwrap();
        assert_eq!(sent, serde_json::json!({"add": [], "remove": [MIA]}));
        wait_for_label(&mut harness, "Mitglieder (1)");
        assert!(harness.query_by_label("Jonas entfernen").is_some());
        assert!(harness.query_by_label("Mia entfernen").is_none());
    }

    /// Lena manages Jonas's server through Moderation, which ranks over
    /// Stammgäste and Gäste. She does not outrank Moderation: its tab is
    /// off. Stammgäste alone gives her `manage_server`: she can take it
    /// from Kai, not from herself. Gäste carries a flag she lacks: she
    /// cannot give it, but can take it (GEL-88).
    #[test]
    fn the_members_tab_follows_the_ranks_and_the_flags_held() {
        use crate::app::testkit::{
            FakeApi, HOME, LENA, MODERATION, STAMMGAESTE, launcher, wait_for, wait_for_label,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        use serde_json::json;
        let _config = crate::platform::paths::testing::TempConfig::new("role-members-locks");
        const GAESTE: &str = "00000000-0000-4000-8000-0000000000d3";
        let held = Held::default();
        {
            let mut held = held.lock();
            held.insert(LENA.into(), vec![MODERATION.into(), STAMMGAESTE.into()]);
            held.insert(KAI.into(), vec![MODERATION.into(), STAMMGAESTE.into()]);
            held.insert(MIA.into(), vec![GAESTE.into()]);
        }
        let api = FakeApi::start(
            true,
            with_members(Log::default(), held, |server| {
                let rights = json!(["manage_server", "moderate_members"]);
                server["owner_id"] = json!(JONAS);
                server["role"] = json!("member");
                server["permissions"] = rights;
                if let Some(roles) = server["roles"].as_array_mut() {
                    roles[0]["permissions"] = json!(["moderate_members"]);
                    roles[1]["permissions"] = json!(["manage_server"]);
                    let mut guests = roles[1].clone();
                    guests["id"] = json!(GAESTE);
                    guests["name"] = json!("Gäste");
                    guests["position"] = json!(2);
                    guests["permissions"] = json!(["send_files"]);
                    roles.push(guests);
                }
                if let Some(members) = server["members"].as_array_mut() {
                    for m in members {
                        m["role"] = json!(if m["user_id"] == JONAS {
                            "owner"
                        } else {
                            "member"
                        });
                    }
                }
            }),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Neue Rolle");
        click_role(&mut harness, A11y::Link, "Rollen");
        harness.run_steps(4);
        let disabled = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str| {
            h.query_by_role_and_label(A11y::Button, label)
                .unwrap_or_else(|| panic!("{label}"))
                .accesskit_node()
                .is_disabled()
        };
        click_role(&mut harness, A11y::RadioButton, "Mitglieder (2)");
        wait_for_label(&mut harness, "Kai entfernen");
        assert!(disabled(&harness, "Mitglieder hinzufügen"), "Moderation");
        assert!(disabled(&harness, "Kai entfernen"), "Moderation");
        click_role(&mut harness, A11y::Button, "Stammgäste");
        // Kai holds Moderation too: his remove is on only on Stammgäste.
        wait_for(&mut harness, "Stammgäste's members", |h| {
            !disabled(h, "Kai entfernen")
        });
        assert!(!disabled(&harness, "Mitglieder hinzufügen"), "Stammgäste");
        assert!(
            disabled(&harness, "Lena entfernen"),
            "her own manage_server"
        );
        click_role(&mut harness, A11y::Button, "Gäste");
        wait_for_label(&mut harness, "Mia entfernen");
        assert!(
            disabled(&harness, "Mitglieder hinzufügen"),
            "a flag she lacks"
        );
        assert!(harness.query_by_label("Hast du selbst nicht").is_some());
        assert!(
            !disabled(&harness, "Mia entfernen"),
            "taking it needs no flag"
        );
    }

    /// From 8 roles on, the picker has a search: it narrows the roles by
    /// name, ignoring case, and says when none is left (GEL-88).
    #[test]
    fn the_role_picker_searches_from_eight_roles() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        use serde_json::json;
        let _config = crate::platform::paths::testing::TempConfig::new("role-picker-search");
        let api = FakeApi::start(
            true,
            with_members(Log::default(), Held::default(), |server| {
                if let Some(roles) = server["roles"].as_array_mut() {
                    let template = roles[1].clone();
                    for n in 0..6 {
                        let mut role = template.clone();
                        role["id"] = json!(format!("00000000-0000-4000-8000-0000000000e{n}"));
                        role["name"] = json!(format!("Team {n}"));
                        role["position"] = json!(2 + n);
                        roles.push(role);
                    }
                }
            }),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        harness.set_size(egui::vec2(1600.0, 800.0));
        wait_for_label(&mut harness, "Rollen für Jonas");
        click_role(&mut harness, A11y::Link, "Mitglieder");
        harness.run_steps(4);
        click(&mut harness, "Rollen für Jonas");
        wait_for_label(&mut harness, "Rollen verwalten");
        let search = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_label("Rollen suchen")
                .find(|n| n.accesskit_node().role() == A11y::TextInput)
                .map(id_of)
        };
        // The picker's boxes; the rows' own select their member (GEL-121).
        let roles = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_role(A11y::CheckBox)
                .filter(|n| {
                    !n.accesskit_node()
                        .label()
                        .is_some_and(|l| l.ends_with(" auswählen"))
                })
                .count()
        };
        assert_eq!(roles(&harness), 8);
        click_node(&mut harness, "the search", search);
        let typed = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, text: &str| {
            h.query_all_by_label("Rollen suchen")
                .find(|n| n.accesskit_node().role() == A11y::TextInput)
                .expect("the search")
                .type_text(text);
            h.run_steps(2);
        };
        typed(&mut harness, "STAMM");
        wait_for(&mut harness, "one role left", |h| roles(h) == 1);
        assert!(
            harness
                .query_by_role_and_label(A11y::CheckBox, "Stammgäste")
                .is_some()
        );
        typed(&mut harness, "x");
        wait_for_label(&mut harness, "Keine Rolle gefunden.");
        assert_eq!(roles(&harness), 0);
    }

    /// Sicherheit (GEL-154): Mitglieder marks the member whose name holds
    /// a blocked word, and the form sends the limit typed with the words
    /// the server holds.
    #[test]
    fn the_safety_section_marks_and_saves() {
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-safety");
        let log = Log::default();
        let seen = log.clone();
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                    "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            if path == format!("/servers/{HOME}/safety") {
                seen.lock().push((method.into(), path.into(), body.into()));
                return Some(Reply::json(serde_json::json!({
                    "mention_limit": null, "blocked_name_words": ["spam"],
                    "flagged_members": [JONAS]
                })));
            }
            inner(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Name enthält ein gesperrtes Wort");
        click_role(&mut harness, A11y::Link, "Sicherheit");
        harness.run_steps(4);
        let field = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_label("Erwähnungen pro Nachricht")
                .find(|n| n.accesskit_node().role() == A11y::TextInput)
                .map(id_of)
        };
        click_node(&mut harness, "the mention limit", field);
        harness
            .query_all_by_label("Erwähnungen pro Nachricht")
            .find(|n| n.accesskit_node().role() == A11y::TextInput)
            .expect("the field")
            .type_text("20");
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        let path = format!("/servers/{HOME}/safety");
        wait_for(&mut harness, "the save", |_| {
            !logged(&log, "PUT", &path).is_empty()
        });
        let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({
                "mention_limit": 20, "blocked_name_words": ["spam"],
                "wait_minutes": null, "min_account_age_days": null
            })
        );
    }

    /// GEL-841: what is typed while the safety form saves stays as an
    /// unsaved change once the answer comes.
    #[test]
    fn a_draft_typed_during_a_safety_save_stays() {
        use crate::app::testkit::{FakeApi, HOME, Reply, click_node, launcher, wait_for};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-draft");
        let log = Log::default();
        let seen = log.clone();
        let (answer, held) = std::sync::mpsc::channel::<()>();
        let held = parking_lot::Mutex::new(held);
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let api = FakeApi::start(true, move |method, path, body| {
            if path == format!("/servers/{HOME}/safety") {
                seen.lock().push((method.into(), path.into(), body.into()));
                let limit = (method == "PUT").then(|| {
                    held.lock().recv().expect("the test lets it go");
                    20
                });
                return Some(Reply::json(serde_json::json!({
                    "mention_limit": limit, "blocked_name_words": [],
                    "flagged_members": [], "wait_minutes": null,
                    "min_account_age_days": null, "joins_pause": null
                })));
            }
            inner(method, path, body)
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-sicherheit"),
        );
        let limit = "Erwähnungen pro Nachricht";
        click_node(&mut harness, limit, |h| {
            h.query_by_role_and_label(A11y::TextInput, limit).map(id_of)
        });
        harness
            .get_by_role_and_label(A11y::TextInput, limit)
            .type_text("20");
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        let path = format!("/servers/{HOME}/safety");
        wait_for(&mut harness, "the save on its way", |_| {
            !logged(&log, "PUT", &path).is_empty()
        });

        let words = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.get_by_role_and_label(A11y::MultilineTextInput, texts::safety_words_label())
                .accesskit_node()
                .value()
                .unwrap_or_default()
        };
        let field =
            harness.get_by_role_and_label(A11y::MultilineTextInput, texts::safety_words_label());
        field.focus();
        harness.run_steps(2);
        harness.event(egui::Event::Text("werbung".into()));
        harness.run_steps(2);
        assert_eq!(words(&harness), "werbung");
        answer.send(()).expect("the answer waits");
        wait_for(&mut harness, "the answer", |h| {
            h.query_by_label(gelabber_i18n::common::saved()).is_some()
        });
        harness.run_steps(2);
        assert_eq!(words(&harness), "werbung");
        assert!(state(&harness.ctx).lock().safety.unsaved());
    }

    /// GEL-328: a server image picked in the chooser opens the crop
    /// dialog first; "Anwenden" uploads it at 256×256.
    #[test]
    fn a_picked_server_image_uploads_once_cropped() {
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, raw_body, wait_for, workspace};
        use crate::platform::files::{Choosers, set_choosers};
        use egui_kittest::kittest::Queryable;
        let config = crate::platform::paths::testing::TempConfig::new("server-image-crop");
        let file = config.dir.join("icon.png");
        image::RgbaImage::from_pixel(300, 200, image::Rgba([200, 120, 40, 255]))
            .save(&file)
            .expect("png");
        let uploads: std::sync::Arc<parking_lot::Mutex<Vec<Vec<u8>>>> = Default::default();
        let kept = uploads.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if (method, path) == ("PUT", format!("/servers/{HOME}/icon").as_str()) {
                kept.lock().push(raw_body());
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                server["icon_url"] = "/api/server-icons/neu.jpg".into();
                return Some(Reply::json(server));
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        // No chooser here: the window's own path field asks.
        set_choosers(
            &harness.ctx,
            Choosers {
                bus: None,
                portal: false,
                native: false,
                osascript: "gelabber-test-no-osascript".into(),
                zenity: "gelabber-test-no-zenity".into(),
                kdialog: "gelabber-test-no-kdialog".into(),
                downloads: None,
                start: Some(config.dir.clone()),
            },
        );
        click(&mut harness, "Bild hochladen");
        wait_for(&mut harness, "the path field", |h| {
            h.query_by_label("Dateipfad").is_some()
        });
        crate::screens::auth::tests::type_into(
            &mut harness,
            "Dateipfad",
            &file.display().to_string(),
        );
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the crop dialog", |h| {
            h.query_by_label("Bild zuschneiden").is_some()
        });
        crate::app::testkit::wait_until_idle(&mut harness);
        assert!(uploads.lock().is_empty());
        click(&mut harness, "Anwenden");
        wait_for(&mut harness, "the upload", |_| !uploads.lock().is_empty());
        let picture = image::load_from_memory(&uploads.lock()[0]).expect("an image");
        assert_eq!((picture.width(), picture.height()), (256, 256));
    }

    /// What was written, and with which body (of a picture its size).
    type Writes = Arc<Mutex<Vec<(String, String)>>>;

    /// Wohnzimmer with "Filme." and no banner, until written; or it is
    /// `refused` to go without a description.
    fn described_api(refused: bool) -> (crate::app::testkit::FakeApi, Writes) {
        use crate::app::testkit::{FakeApi, HOME, Reply, raw_body, workspace};
        let log = Writes::default();
        let kept = log.clone();
        let own = Mutex::new((serde_json::Value::Null, serde_json::json!("Filme.")));
        let api = FakeApi::start(true, move |method, path, body| {
            let base = format!("/servers/{HOME}");
            let banner = format!("{base}/banner");
            let mut own = own.lock();
            let fill = |server: &mut serde_json::Value,
                        own: &(serde_json::Value, serde_json::Value)| {
                server["banner_url"] = own.0.clone();
                server["description"] = own.1.clone();
            };
            if method == "PUT" && path == banner {
                let picture = image::load_from_memory(&raw_body()).expect("an image");
                let size = format!("{}x{}", picture.width(), picture.height());
                kept.lock().push(("PUT banner".into(), size));
                own.0 = "/api/server-banners/neu".into();
            } else if method == "DELETE" && path == banner {
                kept.lock().push(("DELETE banner".into(), String::new()));
                own.0 = serde_json::Value::Null;
            } else if method == "PATCH" && path == base {
                kept.lock().push(("PATCH".into(), body.to_owned()));
                if refused {
                    let mut reply = Reply::error(422, "validation_failed");
                    reply.body["fields"] = serde_json::json!({"description": "required"});
                    return Some(reply);
                }
                let sent: serde_json::Value = serde_json::from_str(body).ok()?;
                own.1 = sent["description"].clone();
            } else {
                let mut reply = workspace(method, path)?;
                match path {
                    "/servers" => fill(&mut reply.body[0], &own),
                    p if p == base => fill(&mut reply.body, &own),
                    _ => {}
                }
                return Some(reply);
            }
            let mut server = workspace("GET", "/servers")?.body[0].clone();
            fill(&mut server, &own);
            Some(Reply::json(server))
        });
        (api, log)
    }

    fn described(harness: &egui_kittest::Harness<'_, crate::Launcher>) -> (String, String) {
        use egui_kittest::kittest::{NodeT, Queryable};
        let field = harness
            .get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Beschreibung");
        let node = field.accesskit_node();
        (
            node.value().unwrap_or_default(),
            node.description().unwrap_or_default(),
        )
    }

    fn describe(harness: &mut egui_kittest::Harness<'_, crate::Launcher>, text: &str) {
        use egui_kittest::kittest::Queryable;
        let role = egui::accesskit::Role::MultilineTextInput;
        harness.get_by_role_and_label(role, "Beschreibung").focus();
        harness.step();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.step();
        if text.is_empty() {
            harness.key_press(egui::Key::Backspace);
        } else {
            harness
                .get_by_role_and_label(role, "Beschreibung")
                .type_text(text);
        }
        harness.step();
    }

    /// GEL-130: a banner uploads at 960×320 once cropped, and goes again.
    #[test]
    fn a_banner_uploads_once_cropped_and_goes_again() {
        use crate::app::testkit::{wait_for, wait_until_idle};
        use egui_kittest::kittest::Queryable;
        let config = crate::platform::paths::testing::TempConfig::new("server-banner");
        let file = config.dir.join("wide.png");
        image::RgbaImage::from_pixel(400, 300, image::Rgba([40, 160, 40, 255]))
            .save(&file)
            .expect("png");
        let (api, log) = described_api(false);
        let mut harness = unsaved_page(&api);
        assert!(harness.query_by_label("Entfernen").is_none());
        let ctx = harness.ctx.clone();
        let file = controls::ImageFile::Path(file);
        let flow = controls::ImageFlow::open(&ctx, file, crate::widgets::crop::CropTarget::BANNER);
        state(&ctx).lock().banner.image = Some(flow);
        wait_for(&mut harness, "the crop dialog", |h| {
            h.query_by_label("Bild zuschneiden").is_some()
        });
        wait_until_idle(&mut harness);
        assert!(log.lock().is_empty());
        click(&mut harness, "Anwenden");
        wait_for(&mut harness, "the banner", |h| {
            h.query_by_label("Entfernen").is_some()
        });
        click(&mut harness, "Entfernen");
        wait_for(&mut harness, "no banner", |h| {
            h.query_by_label("Entfernen").is_none() && log.lock().len() > 1
        });
        let expected = [("PUT banner", "960x320"), ("DELETE banner", "")];
        assert_eq!(*log.lock(), expected.map(|(a, b)| (a.into(), b.into())));
    }

    /// GEL-130: the description saves without the name, and is unsaved
    /// until then: "Zurücksetzen" brings it back.
    #[test]
    fn the_description_saves_alone_and_resets() {
        use crate::app::testkit::{click_role, click_save, wait_for, wait_for_label};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("server-description");
        let (api, log) = described_api(false);
        let mut harness = unsaved_page(&api);
        assert_eq!(described(&harness).0, "Filme.");
        describe(&mut harness, "Spiele.");
        wait_for_label(&mut harness, "Zurücksetzen");
        click_role(&mut harness, A11y::Button, "Zurücksetzen");
        wait_for(&mut harness, "the reset", |h| described(h).0 == "Filme.");

        describe(&mut harness, "Spiele und Filme.");
        click_save(&mut harness);
        wait_for(&mut harness, "the save", |h| {
            h.query_by_label("Zurücksetzen").is_none()
        });
        assert_eq!(described(&harness).0, "Spiele und Filme.");
        let sent = r#"{"description":"Spiele und Filme."}"#;
        assert_eq!(*log.lock(), [("PATCH".to_owned(), sent.to_owned())]);
    }

    /// GEL-130: while the server is in the directory its description cannot
    /// go, and the field says why.
    #[test]
    fn a_listed_server_keeps_its_description() {
        use crate::app::testkit::{click_save, wait_for};
        let _config = crate::platform::paths::testing::TempConfig::new("server-listed-text");
        let (api, _log) = described_api(true);
        let mut harness = unsaved_page(&api);
        describe(&mut harness, "");
        click_save(&mut harness);
        wait_for(&mut harness, "the reason", |h| {
            described(h)
                .1
                .contains("Im Verzeichnis braucht der Server eine Beschreibung.")
        });
    }

    /// GEL-203: Allgemein holds the server's default notification level,
    /// saved as it is picked and shown as the server answered.
    #[test]
    fn the_default_notification_level_is_saved_as_picked() {
        use crate::app::testkit::{FakeApi, HOME, Reply, click, launcher, wait_for, workspace};
        use egui::accesskit::Toggled;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-notify");
        let log = Log::default();
        let seen = log.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("PATCH", format!("/servers/{HOME}").as_str()) {
                seen.lock().push((method.into(), path.into(), body.into()));
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                server["default_notify_level"] = "mentions".into();
                return Some(Reply::json(server));
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        harness.set_size(egui::vec2(1280.0, 1800.0));
        let toggled = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str| {
            h.query_by_label(label)
                .and_then(|n| n.accesskit_node().toggled())
        };
        wait_for(&mut harness, "the default level", |h| {
            toggled(h, "Alle Nachrichten") == Some(Toggled::True)
        });
        assert_eq!(toggled(&harness, "Nur @Erwähnungen"), Some(Toggled::False));
        click(&mut harness, "Nur @Erwähnungen");
        let path = format!("/servers/{HOME}");
        wait_for(&mut harness, "the answer", |h| {
            toggled(h, "Nur @Erwähnungen") == Some(Toggled::True)
                && !logged(&log, "PATCH", &path).is_empty()
        });
        let sent: serde_json::Value =
            serde_json::from_str(&logged(&log, "PATCH", &path)[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({"default_notify_level": "mentions"})
        );
        assert_eq!(toggled(&harness, "Alle Nachrichten"), Some(Toggled::False));
    }

    /// GEL-198: Allgemein sets the AFK channel among the voice channels and
    /// the time, each saved as it is picked; the time waits for a channel.
    #[test]
    fn the_afk_channel_and_time_are_saved_as_picked() {
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, workspace};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-afk");
        let log = Log::default();
        let seen = log.clone();
        let afk = std::sync::Arc::new(parking_lot::Mutex::new(
            serde_json::json!({"afk_channel_id": null, "afk_timeout_s": 900}),
        ));
        let put = |server: &mut serde_json::Value, afk: &serde_json::Value| {
            for (field, value) in afk.as_object().unwrap() {
                server[field] = value.clone();
            }
        };
        let api = FakeApi::start(true, move |method, path, body| {
            let home = format!("/servers/{HOME}");
            if (method, path) == ("PATCH", home.as_str()) {
                seen.lock().push((method.into(), path.into(), body.into()));
                put(&mut afk.lock(), &serde_json::from_str(body).unwrap());
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                put(&mut server, &afk.lock());
                return Some(Reply::json(server));
            }
            let mut reply = workspace(method, path)?;
            if path == "/servers" {
                put(&mut reply.body[0], &afk.lock());
            } else if path == home {
                put(&mut reply.body, &afk.lock());
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        harness.set_size(egui::vec2(1280.0, 1800.0));
        let enabled = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str| {
            h.query_by_label(label)
                .is_some_and(|n| !n.accesskit_node().is_disabled())
        };
        wait_for(&mut harness, "the channel's select", |h| {
            enabled(h, "AFK-Kanal")
        });
        assert!(!enabled(&harness, "Zeit bis AFK"), "no channel yet");
        click(&mut harness, "AFK-Kanal");
        click_role(&mut harness, A11y::ListBoxOption, "Wohnzimmer");
        wait_for(&mut harness, "the time's select", |h| {
            enabled(h, "Zeit bis AFK")
        });
        click(&mut harness, "Zeit bis AFK");
        click_role(&mut harness, A11y::ListBoxOption, "5 Minuten");
        let path = format!("/servers/{HOME}");
        wait_for(&mut harness, "both saves", |_| {
            logged(&log, "PATCH", &path).len() == 2
        });
        let sent: Vec<serde_json::Value> = logged(&log, "PATCH", &path)
            .iter()
            .map(|body| serde_json::from_str(body).unwrap())
            .collect();
        assert_eq!(
            sent,
            [
                serde_json::json!({"afk_channel_id": VOICE}),
                serde_json::json!({"afk_timeout_s": 300}),
            ]
        );
    }

    /// Allgemein of a server whose settings hold `welcome`, the writes to
    /// the server going to the log.
    fn welcome_page(
        log: &Log,
        welcome: serde_json::Value,
    ) -> (
        crate::app::testkit::FakeApi,
        egui_kittest::Harness<'static, crate::setup::Launcher>,
    ) {
        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for_label, workspace};
        let seen = log.clone();
        let held = parking_lot::Mutex::new(welcome);
        let put = |server: &mut serde_json::Value, held: &serde_json::Value| {
            for (field, value) in held.as_object().unwrap() {
                server[field] = value.clone();
            }
        };
        let api = FakeApi::start(true, move |method, path, body| {
            let home = format!("/servers/{HOME}");
            if (method, path) == ("PATCH", home.as_str()) {
                seen.lock().push((method.into(), path.into(), body.into()));
                let mut patch: serde_json::Value = serde_json::from_str(body).unwrap();
                if patch["system_channel_id"] == "" {
                    patch["system_channel_id"] = serde_json::Value::Null;
                }
                put(&mut held.lock(), &patch);
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                put(&mut server, &held.lock());
                return Some(Reply::json(server));
            }
            let mut reply = workspace(method, path)?;
            if path == "/servers" {
                put(&mut reply.body[0], &held.lock());
            } else if path == home {
                put(&mut reply.body, &held.lock());
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        harness.set_size(egui::vec2(1280.0, 1800.0));
        wait_for_label(&mut harness, "AFK-Kanal");
        (api, harness)
    }

    /// GEL-138: switched on, the lines go to the first channel that new
    /// members see; one limited to roles can be chosen and says so.
    #[test]
    fn the_welcome_messages_switch_on_and_off_and_take_a_channel() {
        use crate::app::testkit::{ALLGEMEIN, HOME, SPIELE, wait_for};
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        const CHANNEL: &str = "Kanal für Willkommensnachrichten";
        const LINES: &str = "Willkommensnachrichten";
        const NOTE: &str = "Dieser Kanal ist auf Rollen beschränkt";
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-welcome");
        let log = Log::default();
        let off = serde_json::json!({"system_channel_id": null});
        let (_api, mut harness) = welcome_page(&log, off);
        let path = format!("/servers/{HOME}");
        let saved = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, n: usize| {
            wait_for(h, "the save", |_| logged(&log, "PATCH", &path).len() == n);
            crate::app::testkit::wait_until_idle(h);
        };
        // The row and the switch in it share the label.
        let switch = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
            click_node(h, LINES, |h| h.query_all_by_label(LINES).next().map(id_of));
        };
        assert!(harness.query_by_label(CHANNEL).is_none());
        switch(&mut harness);
        saved(&mut harness, 1);
        assert_eq!(harness.query_all_by_label_contains(NOTE).count(), 0);
        click(&mut harness, CHANNEL);
        click_role(&mut harness, A11y::ListBoxOption, "spiele");
        saved(&mut harness, 2);
        assert!(crate::screens::auth::tests::painted(&harness, NOTE));
        switch(&mut harness);
        saved(&mut harness, 3);
        assert!(harness.query_by_label(CHANNEL).is_none());
        let sent: Vec<serde_json::Value> = logged(&log, "PATCH", &path)
            .iter()
            .map(|body| serde_json::from_str(body).unwrap())
            .collect();
        assert_eq!(
            sent,
            [ALLGEMEIN, SPIELE, ""].map(|id| serde_json::json!({"system_channel_id": id}))
        );
    }

    /// Raid protection (GEL-157): the waits the server holds are chosen,
    /// and the ones picked go with the other safety fields.
    #[test]
    fn the_safety_section_saves_the_waits() {
        use crate::app::testkit::{
            FakeApi, HOME, Reply, click_save, launcher, wait_for, wait_for_label,
        };
        use egui::accesskit::Role as A11y;
        let _config = crate::platform::paths::testing::TempConfig::new("server-settings-waits");
        let log = Log::default();
        let seen = log.clone();
        let inner = with_jonas(std::sync::Arc::default(), std::sync::Arc::default());
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                    "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            if path == format!("/servers/{HOME}/safety") {
                seen.lock().push((method.into(), path.into(), body.into()));
                return Some(Reply::json(serde_json::json!({
                    "mention_limit": null, "blocked_name_words": [],
                    "flagged_members": [], "wait_minutes": 60,
                    "min_account_age_days": null, "joins_pause": null
                })));
            }
            inner(method, path, body)
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-sicherheit"),
        );
        wait_for_label(&mut harness, "Konto muss älter sein als");
        click(&mut harness, "Konto muss älter sein als");
        click_role(&mut harness, A11y::ListBoxOption, "7 Tage");
        click(&mut harness, "Wartezeit für neue Mitglieder");
        click_role(&mut harness, A11y::ListBoxOption, "Aus");
        click_save(&mut harness);
        let path = format!("/servers/{HOME}/safety");
        wait_for(&mut harness, "the save", |_| {
            !logged(&log, "PUT", &path).is_empty()
        });
        let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({
                "mention_limit": null, "blocked_name_words": [],
                "wait_minutes": null, "min_account_age_days": 7
            })
        );
    }

    /// `serverSettingsSections`: who sees which section, with the
    /// directory off and on.
    #[test]
    fn the_sections_follow_the_rights() {
        let server = |role: &str, perms: &[&str]| -> Server {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::nil(), "name": "W", "owner_id": Uuid::nil(), "icon_url": null,
                "created_at": "2026-01-01T00:00:00Z", "role": role,
                "default_notify_level": "all", "afk_timeout_s": 900,
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "adult": false, "adult_notice": false, "channel_notices": [],
                "permissions": perms, "blocked": false, "member_permissions": []
            }))
            .unwrap()
        };
        let member = |perms: &[&str]| server("member", perms);
        assert_eq!(
            sections(&member(&["manage_server", "moderate_members"]), None),
            [
                "allgemein",
                "regeln",
                "emojis",
                "rollen",
                "bots",
                "integrationen",
                "einladungen",
                "sicherheit",
                "gemeldet",
                "statistik",
                "mitglieder",
                "sperren",
                "protokoll",
                "gefahrenzone"
            ]
        );
        assert_eq!(
            sections(&member(&["manage_server", "moderate_members"]), Some(true)),
            [
                "allgemein",
                "regeln",
                "emojis",
                "rollen",
                "bots",
                "integrationen",
                "einladungen",
                "sicherheit",
                "verzeichnis",
                "gemeldet",
                "statistik",
                "mitglieder",
                "sperren",
                "protokoll",
                "gefahrenzone"
            ]
        );
        // Either right shows the audit log (GEL-140).
        assert_eq!(
            sections(&member(&["manage_server"]), Some(true)),
            [
                "allgemein",
                "regeln",
                "emojis",
                "rollen",
                "bots",
                "integrationen",
                "einladungen",
                "sicherheit",
                "statistik",
                "mitglieder",
                "protokoll",
                "gefahrenzone"
            ]
        );
        assert_eq!(
            sections(&member(&["moderate_members"]), Some(true)),
            [
                "emojis",
                "verzeichnis",
                "gemeldet",
                "mitglieder",
                "sperren",
                "protokoll",
                "gefahrenzone"
            ]
        );
        assert_eq!(
            sections(&member(&["moderate_members"]), None),
            [
                "emojis",
                "gemeldet",
                "mitglieder",
                "sperren",
                "protokoll",
                "gefahrenzone"
            ]
        );
        // Switched off, it stays to say so (GEL-219); unknown, it waits.
        assert_eq!(
            sections(&member(&["moderate_members"]), Some(false)),
            [
                "emojis",
                "verzeichnis",
                "gemeldet",
                "mitglieder",
                "sperren",
                "protokoll",
                "gefahrenzone"
            ]
        );
        assert_eq!(
            sections(&member(&[]), Some(false)),
            ["emojis", "mitglieder", "gefahrenzone"]
        );
        assert_eq!(
            sections(&member(&[]), Some(true)),
            ["emojis", "mitglieder", "gefahrenzone"]
        );
        // The owner holds every right, as the web's `can`, even before the
        // list says so.
        assert_eq!(
            sections(&server("owner", &[]), Some(true)),
            [
                "emojis",
                "vorlagen",
                "verzeichnis",
                "gemeldet",
                "mitglieder",
                "sperren",
                "protokoll",
                "gefahrenzone"
            ]
        );
        // Flagged messages (GEL-136): `manage_messages` alone is enough;
        // `manage_server` alone is not.
        assert_eq!(
            sections(&member(&["manage_messages"]), Some(true)),
            ["emojis", "gemeldet", "mitglieder", "gefahrenzone"]
        );
        assert!(!sections(&member(&["manage_server"]), None).contains(&"gemeldet"));
    }

    /// The page is called what the server menu's entry to it says
    /// (GEL-166): "Servereinstellungen" for who manages the server,
    /// "Mitglieder" for everyone else, moderators too.
    #[test]
    fn the_title_matches_the_menu_entry() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let member = |perms: &[&str]| -> Server {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::nil(), "name": "W", "owner_id": Uuid::nil(), "icon_url": null,
                "created_at": "2026-01-01T00:00:00Z", "role": "member",
                "default_notify_level": "all", "afk_timeout_s": 900,
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "adult": false, "adult_notice": false, "channel_notices": [],
                "permissions": perms, "blocked": false, "member_permissions": []
            }))
            .unwrap()
        };
        assert_eq!(title(&member(&["manage_server"])), "Servereinstellungen");
        assert_eq!(title(&member(&["moderate_members"])), "Mitglieder");
        assert_eq!(title(&member(&[])), "Mitglieder");
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(title(&member(&[])), "Members");
        assert_eq!(title(&member(&["manage_server"])), "Server settings");
    }

    /// The page, wide enough for its forms, once the limits are read.
    fn unsaved_page(
        api: &crate::app::testkit::FakeApi,
    ) -> egui_kittest::Harness<'static, crate::Launcher> {
        use crate::app::testkit::{HOME, launcher, wait_for_label, wait_until_idle};
        let mut harness = launcher(api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Servername");
        wait_until_idle(&mut harness);
        harness
    }

    fn name_value(harness: &egui_kittest::Harness<'_, crate::Launcher>) -> Option<String> {
        use egui_kittest::kittest::{NodeT, Queryable};
        harness
            .get_by_role_and_label(egui::accesskit::Role::TextInput, "Servername")
            .accesskit_node()
            .value()
    }

    /// GEL-134: Esc, a link in the sidebar and the window's close button
    /// ask before an unsaved name is lost; "Abbrechen" stays with it,
    /// "Verwerfen" goes where the user wanted to.
    #[test]
    fn an_unsaved_name_asks_before_it_is_lost() {
        use crate::app::testkit::{
            FakeApi, HOME, SPIELE, click_role, wait_for, wait_for_label, wait_for_path, workspace,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        const QUESTION: &str = "Änderungen verwerfen?";
        let _config = crate::platform::paths::testing::TempConfig::new("settings-unsaved");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = unsaved_page(&api);
        crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
        wait_for_label(&mut harness, "Zurücksetzen");
        let typed = name_value(&harness);

        harness.key_press(egui::Key::Escape);
        wait_for_label(&mut harness, QUESTION);
        click_role(&mut harness, A11y::Button, "Abbrechen");
        wait_for(&mut harness, "the question to go", |h| {
            h.query_by_label(QUESTION).is_none()
        });
        assert_eq!(name_value(&harness), typed);
        wait_for_path(&mut harness, &format!("/s/{HOME}/settings"));

        let app = harness.state_mut().app().expect("the app");
        assert!(app.nav_mut().holds_window());
        wait_for_label(&mut harness, QUESTION);
        click_role(&mut harness, A11y::Button, "Abbrechen");
        wait_for(&mut harness, "the question to go", |h| {
            h.query_by_label(QUESTION).is_none()
        });

        let channel = format!("/s/{HOME}/c/{SPIELE}");
        harness
            .state_mut()
            .app()
            .expect("the app")
            .navigate(&channel);
        wait_for_label(&mut harness, QUESTION);
        click_role(&mut harness, A11y::Button, "Verwerfen");
        wait_for_path(&mut harness, &channel);
    }

    /// GEL-134: a save that ends while the question is open leaves without
    /// an answer; the question goes with the page, so the next settings page
    /// shows none and closes on Esc.
    #[test]
    fn a_save_that_ends_takes_the_leave_question_along() {
        use crate::app::testkit::{
            FakeApi, HOME, click_save, wait_for_label, wait_for_path, wait_until, workspace,
        };
        use egui_kittest::kittest::Queryable;
        const QUESTION: &str = "Änderungen verwerfen?";
        let _config = crate::platform::paths::testing::TempConfig::new("settings-late-save");
        let gate = std::sync::Arc::new(parking_lot::Mutex::new(()));
        let saves = gate.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            let path_of_server = format!("/servers/{HOME}");
            if (method, path) == ("PATCH", path_of_server.as_str()) {
                drop(saves.lock());
                let mut reply = workspace("GET", path)?;
                reply.body["name"] = "Wohnzimmer neu".into();
                return Some(reply);
            }
            workspace(method, path)
        });
        let mut harness = unsaved_page(&api);
        crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
        let saving = gate.lock();
        click_save(&mut harness);
        harness.key_press(egui::Key::Escape);
        wait_for_label(&mut harness, QUESTION);
        drop(saving);
        wait_until(&mut harness, "the settings to close", |h| {
            let app = h.state_mut().app().expect("the app");
            app.nav().location().path != format!("/s/{HOME}/settings")
        });

        let app = harness.state_mut().app().expect("the app");
        app.navigate("/settings/appearance");
        wait_for_path(&mut harness, "/settings/appearance");
        harness.run_steps(3);
        assert!(harness.query_by_label(QUESTION).is_none());
        harness.key_press(egui::Key::Escape);
        wait_until(&mut harness, "Esc to close the page", |h| {
            let app = h.state_mut().app().expect("the app");
            app.nav().location().path != "/settings/appearance"
        });
    }

    /// GEL-134: the app's own move, as when the user was removed from the
    /// server, takes the open question along.
    #[test]
    fn the_apps_own_move_takes_the_leave_question_along() {
        use crate::app::testkit::{FakeApi, wait_for_label, wait_for_path, workspace};
        use egui_kittest::kittest::Queryable;
        const QUESTION: &str = "Änderungen verwerfen?";
        let _config = crate::platform::paths::testing::TempConfig::new("settings-own-move");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = unsaved_page(&api);
        crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
        harness.key_press(egui::Key::Escape);
        wait_for_label(&mut harness, QUESTION);
        let app = harness.state_mut().app().expect("the app");
        app.nav_mut().replace("/settings/appearance");
        wait_for_path(&mut harness, "/settings/appearance");
        harness.run_steps(3);
        assert!(harness.query_by_label(QUESTION).is_none());
    }

    /// GEL-134: a link to another section of the open page goes there and
    /// keeps what was typed, without a question.
    #[test]
    fn an_unsaved_name_survives_the_way_to_another_section() {
        use crate::app::testkit::{FakeApi, HOME, wait_for, wait_for_label, workspace};
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("settings-section");
        let api = FakeApi::start(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                reply.body["role"] = "owner".into();
            }
            Some(reply)
        });
        let mut harness = unsaved_page(&api);
        crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
        wait_for_label(&mut harness, "Zurücksetzen");
        let typed = name_value(&harness);
        let top = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Servername")
                .rect()
                .top()
        };
        let before = top(&harness);

        let section = format!("/s/{HOME}/settings#server-settings-rollen");
        let app = harness.state_mut().app().expect("the app");
        app.navigate(&section);
        wait_for(&mut harness, "the jump to the section", |h| {
            top(h) < before - 100.0
        });
        assert_eq!(name_value(&harness), typed);
        assert!(harness.query_by_label("Änderungen verwerfen?").is_none());
        let app = harness.state_mut().app().expect("the app");
        assert!(app.nav().unsaved());
    }

    /// GEL-134: "Zurücksetzen" brings the saved name back without a
    /// question, and leaving asks nothing then.
    #[test]
    fn a_reset_name_is_nothing_unsaved() {
        use crate::app::testkit::{
            FakeApi, HOME, click_role, wait_for, wait_for_label, wait_until, workspace,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("settings-reset");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = unsaved_page(&api);
        assert!(harness.query_by_label("Zurücksetzen").is_none());
        crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
        click_role(&mut harness, A11y::Button, "Zurücksetzen");
        wait_for(&mut harness, "the reset", |h| {
            h.query_by_label("Zurücksetzen").is_none()
        });
        assert_eq!(name_value(&harness).as_deref(), Some("Wohnzimmer"));
        harness.key_press(egui::Key::Escape);
        wait_until(&mut harness, "the settings to close", |h| {
            let app = h.state_mut().app().expect("the app");
            app.nav().location().path != format!("/s/{HOME}/settings")
        });
        wait_for_label(&mut harness, "Einstellungen");
    }

    /// GEL-134: "Server löschen" waits for the exact name; the unsaved
    /// form goes with the server, without a second question.
    #[test]
    fn the_owner_deletes_the_server_by_its_name() {
        use crate::app::testkit::{
            FakeApi, HOME, Reply, click_last, click_section, wait_for, wait_for_label, workspace,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _config = crate::platform::paths::testing::TempConfig::new("settings-delete");
        let api = FakeApi::start(true, |method, path, _| {
            if (method, path) == ("DELETE", format!("/servers/{HOME}").as_str()) {
                return Some(Reply::status(204, serde_json::Value::Null));
            }
            let mut reply = workspace(method, path)?;
            match path {
                "/servers" => reply.body[0]["role"] = "owner".into(),
                p if p == format!("/servers/{HOME}") => reply.body["role"] = "owner".into(),
                _ => {}
            }
            Some(reply)
        });
        let mut harness = unsaved_page(&api);
        crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
        click_section(&mut harness, "Gefahrenzone");
        click_last(&mut harness, A11y::Button, "Server löschen");
        wait_for_label(&mut harness, "Server „Wohnzimmer“ endgültig löschen?");
        let field = "Name des Servers zur Bestätigung";
        let waits = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all_by_role_and_label(A11y::Button, "Server löschen")
                .last()
                .expect("the button")
                .accesskit_node()
                .is_disabled()
        };
        assert!(waits(&harness));
        crate::screens::auth::tests::type_into(&mut harness, field, "Wohn");
        harness.step();
        assert!(waits(&harness));
        crate::screens::auth::tests::type_into(&mut harness, field, "zimmer");
        harness.step();
        assert!(!waits(&harness));
        click_last(&mut harness, A11y::Button, "Server löschen");
        let delete = format!("DELETE /servers/{HOME}");
        wait_for(&mut harness, "the delete", |_| api.saw(&delete));
        wait_for(&mut harness, "the way off the page", |h| {
            h.query_by_label("Servername").is_none()
        });
        assert!(harness.query_by_label("Änderungen verwerfen?").is_none());
    }
}
