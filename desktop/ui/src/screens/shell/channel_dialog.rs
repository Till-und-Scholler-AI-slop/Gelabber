//! The dialogs of a channel and of a category. Creating asks for a name,
//! the kind and whether it is private; the rest is on the tabs of
//! "Kanal bearbeiten".

use std::cell::Cell;

use egui::{Id, Key, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::models::AFK_TIMES;
use gelabber_client::{
    AudioQuality, Category, CategoryPatch, Channel, ChannelKind, ChannelPatch, ContentWarning,
    ForumTagChanges, NewChannel, Permission, ServerDetail,
};
use gelabber_i18n::{common as common_texts, forums, server_settings as settings_texts, servers};
use uuid::Uuid;

use super::access::{self, Edit, List, Selection, Table};
use super::common::{self, paint_mid};
use super::content_notice;
use super::dialogs::{confirm_delete_category, confirm_delete_channel};
use super::forum_tags::TagsEdit;
use super::new_channel;
use super::state::{self, ChannelAccess, Dialog, TopicEdit, VoiceEdit, VoiceSettings, WarningEdit};
use crate::app::AppCtx;
use crate::icons;
use crate::rules;
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::message_text;
use crate::screens::server_settings::webhooks::Webhooks;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{
    Button, Checkbox, Modal, TextField, eased, focus_ring, keyboard_focus, tabs::tabs, unfold,
};

const CATEGORY: &str = "channel-category";
const WARNING: &str = "channel-warning";
const QUALITY: &str = "channel-quality";
const AFK_TIME: &str = "channel-afk-time";
const SELECTS: [&str; 4] = [CATEGORY, WARNING, QUALITY, AFK_TIME];

/// What the title bar, the tabs, the paddings and the footer of a dialog
/// take of the window's height.
const AROUND: f32 = 210.0;

/// The kinds a channel can be, in the order the dialog offers them.
const KINDS: [ChannelKind; 4] = [
    ChannelKind::Text,
    ChannelKind::Voice,
    ChannelKind::Forum,
    ChannelKind::Media,
];

/// Whether a voice channel is where idle members go (GEL-198), and after
/// how many seconds.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Afk {
    on: bool,
    after: u32,
}

/// The message field as last drawn: the tabs show it only in the first.
struct Topic {
    id: Id,
    wire: String,
    refused: bool,
}

/// "Kanal erstellen" and "Kanal bearbeiten".
pub struct ChannelForm {
    pub server: Uuid,
    /// Tells one opening from the next: a dialog starts at its top.
    opening: Uuid,
    /// The channel being edited; `None` creates one.
    editing: Option<Uuid>,
    kind: ChannelKind,
    name: String,
    category: Option<Uuid>,
    error: Option<String>,
    initial_name: String,
    initial_category: Option<Uuid>,
    access: ChannelAccess,
    /// A voice channel's settings (GEL-158).
    voice: Option<VoiceEdit>,
    /// Chosen and saved, for those who manage the server.
    afk: Option<(Afk, Afk)>,
    topic: TopicEdit,
    drawn_topic: Option<Topic>,
    warning: WarningEdit,
    tags: TagsEdit,
    /// An edited text channel's (GEL-337); they save by themselves.
    webhooks: Option<Webhooks>,
    /// A new channel's lists show the chosen category's until the user
    /// edits one of them (GEL-95).
    follow: bool,
    tab: usize,
    /// The height of the first tab, which the others keep.
    height: f32,
}

impl ChannelForm {
    /// The form with what `source` has, under `name`; without a source a new
    /// channel in `category`.
    pub fn new(
        server: Uuid,
        editing: Option<Uuid>,
        source: Option<&Channel>,
        name: String,
        category: Option<Uuid>,
    ) -> Self {
        let see = source.and_then(|c| List::See.of(c));
        let talk = source.and_then(|c| List::talk(c.kind == ChannelKind::Voice).of(c));
        let warning = source.and_then(|c| c.content_warning);
        let category = source.map_or(category, |c| c.category_id);
        Self {
            server,
            opening: Uuid::new_v4(),
            editing,
            kind: source.map_or(ChannelKind::Text, |c| c.kind),
            initial_name: name.clone(),
            name,
            category,
            initial_category: category,
            error: None,
            access: ChannelAccess {
                value: see.clone(),
                talk: talk.clone(),
                member_query: String::new(),
                initial: see,
                initial_talk: talk,
            },
            voice: source
                .and_then(VoiceSettings::of)
                .map(|settings| VoiceEdit {
                    value: settings.clone(),
                    initial: settings,
                    error: false,
                }),
            afk: None,
            topic: TopicEdit {
                saved: source.and_then(|c| c.topic.clone()).unwrap_or_default(),
                ..TopicEdit::default()
            },
            drawn_topic: None,
            warning: WarningEdit {
                value: warning,
                initial: warning,
            },
            tags: TagsEdit::of(source, editing.is_none()),
            webhooks: editing
                .filter(|_| source.is_some_and(|c| c.kind == ChannelKind::Text))
                .map(Webhooks::of_channel),
            follow: source.is_none(),
            tab: 0,
            height: 0.0,
        }
    }

    /// What the channel list shows of a channel that is not there yet.
    pub(super) fn draft(&self) -> Option<new_channel::Draft> {
        self.editing.is_none().then(|| new_channel::Draft {
            kind: self.kind,
            name: self.stored_name(),
            category: self.category,
            private: self.access.value.is_some(),
        })
    }

    /// The name as the server keeps it.
    fn stored_name(&self) -> String {
        match self.kind {
            ChannelKind::Voice => self.name.trim().to_owned(),
            _ => slug(&self.name),
        }
    }

    fn voice_kind(&self) -> bool {
        self.kind == ChannelKind::Voice
    }

    fn dirty(&self) -> bool {
        self.name != self.initial_name
            || self.category != self.initial_category
            || self.voice.as_ref().is_some_and(|v| v.value != v.initial)
            || self.afk.is_some_and(|(value, initial)| value != initial)
            || self.topic.text.dirty()
            || self.warning.value != self.warning.initial
            || self.kind.holds_posts() && self.tags.dirty()
            // Lists that still show the category's are no input of the user's.
            || !self.follow
                && (!access::same(&self.access.value, &self.access.initial)
                    || !access::same(&self.access.talk, &self.access.initial_talk))
    }
}

/// "Kategorie erstellen" and "Kategorie bearbeiten": the name and the lists
/// its new channels start with (GEL-95).
pub struct CategoryForm {
    pub server: Uuid,
    /// Tells one opening from the next: a dialog starts at its top.
    opening: Uuid,
    editing: Option<Uuid>,
    name: String,
    error: Option<String>,
    access: Selection,
    talk: Selection,
    initial_name: String,
    initial_access: Selection,
    initial_talk: Selection,
    /// "Auch auf {n} Kanäle übertragen" is checked.
    apply: bool,
    query: String,
    tab: usize,
}

impl CategoryForm {
    pub fn new(server: Uuid, editing: Option<&Category>) -> Self {
        let access = editing.and_then(|c| List::See.of_category(c));
        let talk = editing.and_then(|c| List::Talk.of_category(c));
        let name = editing.map(|c| c.name().to_owned()).unwrap_or_default();
        Self {
            server,
            opening: Uuid::new_v4(),
            editing: editing.map(|c| c.id),
            initial_name: name.clone(),
            name,
            error: None,
            initial_access: access.clone(),
            access,
            initial_talk: talk.clone(),
            talk,
            apply: false,
            query: String::new(),
            tab: 0,
        }
    }

    fn dirty(&self) -> bool {
        self.name != self.initial_name
            || self.apply
            || !access::same(&self.access, &self.initial_access)
            || !access::same(&self.talk, &self.initial_talk)
    }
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

/// What the buttons under a dialog say was pressed.
#[derive(Default)]
struct Pressed {
    submit: Cell<bool>,
    cancel: Cell<bool>,
}

impl Pressed {
    /// "Abbrechen" and the main action.
    fn footer(&self, ui: &mut Ui, submit: &str, disabled: bool) {
        let submit = Button::new(submit).primary().disabled(disabled);
        if ui.add(submit).clicked() {
            self.submit.set(true);
        }
        let cancel = Button::new(common_texts::cancel()).ghost();
        if ui.add(cancel).clicked() {
            self.cancel.set(true);
        }
    }
}

/// Draws the channel dialog; false once it is to close.
pub(super) fn channel(ui: &mut Ui, app: &mut AppCtx, form: &mut ChannelForm) -> bool {
    let ctx = ui.ctx().clone();
    // A server left meanwhile takes its dialog along.
    let Some(detail) = app.client.with_state(|s| s.detail(form.server).cloned()) else {
        return false;
    };
    let edited = form.editing.is_some();
    let manages = detail.server.can(Permission::ManageServer);
    if edited && form.voice_kind() && manages && form.afk.is_none() {
        let saved = Afk {
            on: detail.server.afk_channel_id == form.editing,
            after: detail.server.afk_timeout_s,
        };
        form.afk = Some((saved, saved));
    }
    // A new channel starts with the chosen category's lists (GEL-95).
    if form.follow {
        let chosen = detail
            .categories
            .iter()
            .find(|x| Some(x.id) == form.category);
        form.access.value = chosen.and_then(|x| List::See.of_category(x));
        form.access.talk = chosen.and_then(|x| List::Talk.of_category(x));
    }
    let webhooks_open = match form.webhooks.as_mut().filter(|_| manages) {
        Some(webhooks) => {
            webhooks.poll(ui, app, form.server);
            webhooks.covers(&ctx)
        }
        None => {
            form.webhooks = None;
            false
        }
    };
    // An open list takes Esc before the dialog.
    form.tags.takes_escape(&ctx);
    for select in SELECTS {
        controls::select_takes_escape(&ctx, select);
    }
    takes_escape(&ctx, members_id(form.server));

    let title = match (edited, form.category) {
        (true, _) => servers::channel_edit_title().to_owned(),
        (false, category) => detail
            .categories
            .iter()
            .find(|c| Some(c.id) == category)
            .map_or_else(
                || servers::channel_create_title().to_owned(),
                |c| servers::channel_create_in(c.name()),
            ),
    };
    let dirty = form.dirty();
    let modal = Modal::new(("channel-dialog", form.opening), &title)
        .dirty(dirty)
        .covered(form.topic.text.takes_esc() || form.tags.picking(&ctx) || webhooks_open);
    let pressed = Pressed::default();
    let mut done = false;
    let submit = match edited {
        true => common_texts::save(),
        false => servers::form_create(),
    };
    let mut footer = |ui: &mut Ui| pressed.footer(ui, submit, edited && !dirty);
    let output = modal.show(
        &ctx,
        |ui| {
            if edited {
                done = edit_tabs(ui, app, &detail, form, &pressed);
            } else {
                create_fields(ui, app, &detail, form, &pressed);
            }
        },
        Some(&mut footer),
    );
    if pressed.submit.get() && !done {
        done = save_channel(&ctx, app, &detail, form);
    }
    if let Some(webhooks) = form.webhooks.as_mut() {
        webhooks.dialogs(&ctx, app, &detail);
        controls::show_confirm(&ctx);
    }
    !(output.close_requested || pressed.cancel.get() || done)
}

/// The popover "Mitglied hinzufügen" of the channel dialog.
fn members_id(server: Uuid) -> Id {
    table_id(server).with("members")
}

fn table_id(server: Uuid) -> Id {
    Id::unique(("channel-access", server))
}

/// An open popover that remembers so under `id` takes Esc and closes.
fn takes_escape(ctx: &egui::Context, id: Id) {
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

/// The name, the kind and "Privat", which unfolds who sees the channel.
fn create_fields(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    form: &mut ChannelForm,
    pressed: &Pressed,
) {
    ui.spacing_mut().item_spacing.y = space::S4;
    name_field(ui, detail, form, pressed);
    let c = Theme::of(ui.ctx()).c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        text::label(ui, servers::channel_kind_legend(), text::UI, c.text);
        kind_row(ui, &mut form.kind);
    });
    let server = form.server;
    // The switch's row has its own padding.
    ui.spacing_mut().item_spacing.y = 0.0;
    if private_switch(ui, &mut form.access.value) {
        form.follow = false;
    }
    let private = form.access.value.is_some();
    unfold(ui, table_id(server).with("private"), private, |ui| {
        access::seen_count(ui, detail, &form.access.value);
        ui.add_space(space::S2);
        let table = Table {
            id: table_id(server),
            talk: None,
            people: true,
            roles_href: None,
        };
        let before = form.access.value.clone();
        let lists = (&mut form.access.value, &mut form.access.talk);
        access::table(ui, app, table, detail, lists, &mut form.access.member_query);
        form.follow &= before == form.access.value;
    });
}

/// "Privat": on limits `value` to nobody yet. Whether it was flipped.
fn private_switch(ui: &mut Ui, value: &mut Selection) -> bool {
    let mut private = value.is_some();
    let label = servers::channel_private();
    let flipped = controls::switch_row(ui, "private", label, &mut private, false);
    if flipped {
        *value = access::open_to_all(!private);
    }
    flipped
}

fn name_field(ui: &mut Ui, detail: &ServerDetail, form: &mut ChannelForm, pressed: &Pressed) {
    let used = new_channel::name_in_use(&form.name, form.kind, &detail.channels, form.editing);
    let stored = form.stored_name();
    let hint = if used {
        Some(servers::channel_name_in_use().to_owned())
    } else if stored.is_empty() || stored == form.name.trim() {
        None
    } else if form.kind.holds_posts() {
        Some(forums::saved_as(&stored))
    } else {
        Some(servers::channel_saved_as(&stored))
    };
    let field = TextField::new("channel-name", &mut form.name)
        .label(servers::form_name_label())
        .autofocus(true)
        .char_limit(100)
        .hint(hint.as_deref())
        .error(form.error.as_deref())
        .show(ui);
    if field.response.changed() {
        form.error = None;
    }
    if field.submitted {
        pressed.submit.set(true);
    }
}

fn kind_name(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Voice => servers::channel_kind_voice(),
        ChannelKind::Forum => forums::kind(),
        ChannelKind::Media => forums::kind_media(),
        _ => servers::channel_kind_text(),
    }
}

/// Windows lower than this leave a dialog little more than two fields.
const LOW: f32 = 480.0;

/// The four kinds side by side; the arrow keys go from one to the next.
fn kind_row(ui: &mut Ui, chosen: &mut ChannelKind) {
    const ICON: f32 = 20.0;
    // In a low window beside the name, so that "Privat" is in sight.
    let beside = ui.ctx().content_rect().height() < LOW;
    let height = if beside { control::MD } else { 64.0 };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let step = (width + space::S2) / KINDS.len() as f32;
    let id = |kind: ChannelKind| Id::unique(("channel-kind", kind_name(kind)));
    let mut focused = None;
    for (i, kind) in KINDS.into_iter().enumerate() {
        let on = *chosen == kind;
        let min = pos2(row.left() + step * i as f32, row.top());
        let rect = Rect::from_min_size(min, vec2(step - space::S2, height));
        // One Tab stop for the four.
        let sense = if on { Sense::click() } else { Sense::CLICK };
        let response = ui.interact(rect, id(kind), sense);
        let label = kind_name(kind);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
        let rest = if response.hovered() { c.hover } else { c.panel };
        let fill = eased(ui.ctx(), id(kind).with("fill"), on, rest, c.selected);
        let ink = eased(ui.ctx(), id(kind).with("ink"), on, c.muted, c.text);
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), fill);
        let name = Block::single(ui, label, text::UI, ink);
        let (icon, at) = if beside {
            let left = rect.center().x - (ICON + space::S1 + name.width()) / 2.0;
            let icon = pos2(left + ICON / 2.0, rect.center().y);
            (icon, pos2(left + ICON + space::S1, rect.center().y))
        } else {
            let left = rect.center().x - name.width() / 2.0;
            let icon = rect.center_top() + vec2(0.0, 23.0);
            (icon, pos2(left, rect.bottom() - 18.0))
        };
        let icon = Rect::from_center_size(icon, Vec2::splat(ICON));
        icons::paint_centered(ui.painter(), common::channel_icon(kind), icon, ICON, ink);
        paint_mid(ui.painter(), &name, at.x, at.y);
        if response.has_focus() {
            focused = Some(i);
            if keyboard_focus(ui.ctx()) {
                focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
            }
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            *chosen = kind;
        }
    }
    let Some(i) = focused else { return };
    let n = KINDS.len();
    let next = ui.input(|input| {
        if input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::ArrowUp) {
            Some((i + n - 1) % n)
        } else if input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::ArrowDown) {
            Some((i + 1) % n)
        } else {
            None
        }
    });
    if let Some(next) = next {
        *chosen = KINDS[next];
        ui.memory_mut(|m| m.request_focus(id(*chosen)));
    }
}

/// "Übersicht", "Zugriff" and, for a text channel, "Webhooks"; true when
/// the user leaves the dialog through one of them.
fn edit_tabs(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    form: &mut ChannelForm,
    pressed: &Pressed,
) -> bool {
    ui.spacing_mut().item_spacing.y = space::S4;
    let mut labels = vec![
        servers::channel_tab_overview(),
        servers::channel_access_label(),
    ];
    if form.webhooks.is_some() {
        labels.push(settings_texts::webhooks_title());
    }
    if let Some(tab) = tabs(ui, "channel", &labels, form.tab) {
        form.tab = tab;
    }
    let room = ui.ctx().content_rect().height() - AROUND;
    let top = ui.cursor().top();
    let mut done = false;
    match form.tab {
        0 => {
            done = overview(ui, app, detail, form, pressed);
            form.height = ui.cursor().top() - space::S4 - top;
        }
        1 => {
            let id = table_id(form.server);
            let roles = crate::screens::server_settings::roles_href(&detail.server);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                access::seen_count(ui, detail, &form.access.value);
                ui.add_space(space::S2);
                let table = Table {
                    id,
                    talk: Some(List::talk(form.voice_kind())),
                    people: true,
                    roles_href: roles.as_deref(),
                };
                let lists = (&mut form.access.value, &mut form.access.talk);
                let query = &mut form.access.member_query;
                // The link leaves the dialog.
                if access::table(ui, app, table, detail, lists, query)
                    && let Some(href) = &roles
                {
                    app.nav.navigate(href);
                    done = true;
                }
            });
        }
        _ => {
            if let Some(webhooks) = &mut form.webhooks {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    webhooks.section(ui, app, detail);
                });
            }
        }
    }
    // The dialog keeps its height from one tab to the next.
    let used = ui.min_rect().bottom() - top;
    let missing = form.height.min(room) - used;
    if form.tab > 0 && missing > 0.0 {
        ui.allocate_exact_size(vec2(1.0, (missing - space::S4).max(0.0)), Sense::hover());
    }
    done
}

/// The name, the topic and what else a channel of its kind has; true when
/// it is about to be deleted.
fn overview(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    form: &mut ChannelForm,
    pressed: &Pressed,
) -> bool {
    let forum = form.kind.holds_posts();
    name_field(ui, detail, form, pressed);
    let shown = topic_field(ui, app, detail, &mut form.topic, forum);
    form.drawn_topic = Some(Topic {
        id: shown.id,
        refused: shown.code.is_some(),
        wire: shown.wire,
    });
    if forum {
        let me = app.client.with_state(|s| s.me().map(|me| me.id));
        form.tags.show(ui, me.unwrap_or_default(), app.images);
    }
    let mut categories = vec![(None, servers::channel_no_category().to_owned())];
    categories.extend(
        detail
            .categories
            .iter()
            .map(|x| (Some(x.id), x.name().to_owned())),
    );
    let marks = [ContentWarning::Spoiler, ContentWarning::Adult];
    let warnings: Vec<_> = std::iter::once((None, servers::channel_warning_none().to_owned()))
        .chain(marks.map(|w| (Some(w), content_notice::label(w).to_owned())))
        .collect();
    pair(ui, |ui, i| match i {
        0 => {
            let label = servers::channel_category_label();
            choice(ui, CATEGORY, label, &categories, &mut form.category);
        }
        _ => {
            let label = servers::channel_warning_label();
            choice(ui, WARNING, label, &warnings, &mut form.warning.value);
        }
    });
    if let Some(edit) = &mut form.voice {
        voice_settings(ui, edit, pressed);
    }
    if let Some((afk, _)) = &mut form.afk {
        afk_settings(ui, detail, form.editing, afk);
    }
    let delete = Button::new(servers::channel_delete_open()).small();
    if ui.add(delete).clicked()
        && let Some(channel) = detail.channels.iter().find(|c| Some(c.id) == form.editing)
    {
        confirm_delete_channel(ui.ctx(), form.server, channel);
        return true;
    }
    false
}

/// Two fields side by side, or one under the other in a narrow dialog.
fn pair(ui: &mut Ui, mut field: impl FnMut(&mut Ui, usize)) {
    const EACH: f32 = 160.0;
    if ui.available_width() < 2.0 * EACH + space::S3 {
        field(ui, 0);
        field(ui, 1);
        return;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = space::S3;
        ui.columns(2, |sides| {
            for (i, ui) in sides.iter_mut().enumerate() {
                field(ui, i);
            }
        });
    });
}

/// A select under its label.
fn choice<T: Clone + PartialEq>(
    ui: &mut Ui,
    id: &str,
    label: &str,
    options: &[(T, String)],
    value: &mut T,
) {
    let c = Theme::of(ui.ctx()).c;
    let named: Vec<(String, String)> = options
        .iter()
        .enumerate()
        .map(|(i, (_, name))| (i.to_string(), name.clone()))
        .collect();
    let at = options.iter().position(|(v, _)| v == value).unwrap_or(0);
    let mut picked = at.to_string();
    let changed = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            text::label(ui, label, text::UI, c.text);
            controls::select_named(ui, id, Some(label), &named, &mut picked)
        })
        .inner;
    if changed && let Some((v, _)) = picked.parse().ok().and_then(|i: usize| options.get(i)) {
        *value = v.clone();
    }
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
        hint: "",
        bare: false,
        max: 1024,
        gap: space::S2,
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

/// "Benutzerlimit" and "Audioqualität" of a voice channel (GEL-158).
fn voice_settings(ui: &mut Ui, edit: &mut VoiceEdit, pressed: &Pressed) {
    pair(ui, |ui, i| {
        if i == 0 {
            let limit = TextField::new("channel-user-limit", &mut edit.value.limit)
                .label(servers::channel_user_limit_label())
                .placeholder(servers::channel_user_limit_none())
                .error(edit.error.then(servers::channel_user_limit_invalid))
                .show(ui);
            if limit.response.changed() {
                edit.error = false;
            }
            if limit.submitted {
                pressed.submit.set(true);
            }
        } else {
            let options = [
                (AudioQuality::Standard, servers::channel_quality_standard()),
                (AudioQuality::High, servers::channel_quality_high()),
                (AudioQuality::Music, servers::channel_quality_music()),
            ]
            .map(|(quality, name)| (quality, name.to_owned()));
            let label = servers::channel_quality_label();
            choice(ui, QUALITY, label, &options, &mut edit.value.quality);
        }
    });
}

/// "Als AFK-Kanal nutzen": idle members are moved here, after the time
/// under it.
fn afk_settings(ui: &mut Ui, detail: &ServerDetail, own: Option<Uuid>, afk: &mut Afk) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let current = detail.server.afk_channel_id.filter(|id| Some(*id) != own);
        let replaces = current.filter(|_| afk.on).map(|id| {
            let other = detail.channels.iter().find(|c| c.id == id);
            servers::channel_afk_replaces(other.map(Channel::name))
        });
        let label = servers::channel_afk();
        controls::switch_row(
            ui,
            "afk",
            controls::Named::new(label).hint(replaces.as_deref()),
            &mut afk.on,
            false,
        );
        unfold(ui, Id::unique("channel-afk"), afk.on, |ui| {
            ui.add_space(space::S2);
            let times = AFK_TIMES.map(|s| (s, settings_texts::afk_minutes(s / 60)));
            let label = servers::channel_afk_after();
            choice(ui, AFK_TIME, label, &times, &mut afk.after);
        });
    });
}

/// Checks the form and sends it; true when it was sent.
fn save_channel(
    ctx: &egui::Context,
    app: &AppCtx,
    detail: &ServerDetail,
    form: &mut ChannelForm,
) -> bool {
    let voice = form.voice_kind();
    let forum = form.kind.holds_posts();
    // A copy that is made another kind of channel has none of them.
    if !voice {
        form.voice = None;
    }
    if let Some(edit) = &mut form.voice {
        edit.error = edit.value.user_limit().is_none();
    }
    let limit_refused = form.voice.as_ref().is_some_and(|v| v.error);
    let tags_refused = forum && !form.tags.check();
    let topic_refused = form.drawn_topic.as_ref().filter(|t| t.refused);
    if let Some(code) = rules::validate_name(&form.name) {
        form.error = Some(rules::field_message("name", code));
        form.tab = 0;
        return false;
    }
    if limit_refused || tags_refused {
        form.tab = 0;
        return false;
    }
    if let Some(refused) = topic_refused {
        ctx.memory_mut(|m| m.request_focus(refused.id));
        form.tab = 0;
        return false;
    }
    let name = form.name.trim().to_owned();
    // A new channel sends both lists as shown, its category's unless edited
    // (GEL-95).
    let initial = |list| form.editing.map(|_| list);
    let lists = access::request(
        Edit {
            initial: initial(&form.access.initial),
            value: &form.access.value,
        },
        Edit {
            initial: initial(&form.access.initial_talk),
            value: &form.access.talk,
        },
        detail,
    );
    let topic = match &form.drawn_topic {
        Some(drawn) if form.topic.text.dirty() => Some(drawn.wire.clone()),
        // A copy takes its source's.
        _ => Some(form.topic.saved.clone())
            .filter(|saved| form.editing.is_none() && !saved.is_empty()),
    };
    let tags = match forum {
        true => form.tags.changes(),
        false => ForumTagChanges::default(),
    };
    let Some(channel) = form.editing else {
        let settings = form.voice.as_ref().map(|v| &v.value);
        let new = NewChannel {
            name,
            kind: form.kind,
            category: form.category,
            lists,
            topic,
            content_warning: form.warning.value,
            user_limit: settings
                .and_then(VoiceSettings::user_limit)
                .filter(|limit| *limit > 0),
            audio_quality: settings.map_or(AudioQuality::Standard, |v| v.quality),
            require_tag: forum && form.tags.require,
            tags,
        };
        new_channel::create(ctx, app, form.server, new, form.draft());
        return true;
    };
    let renamed = form.stored_name() != form.initial_name;
    let starter = detail
        .channels
        .iter()
        .any(|c| c.id == channel && c.starter_key.is_some());
    app.client.save_forum_tags(form.server, channel, tags);
    let voice = form.voice.as_ref();
    let warning = form.warning;
    let patch = ChannelPatch {
        // The name shown for one a new server starts with is not the stored
        // one.
        name: (!starter || renamed).then_some(name),
        starter_key: (starter && renamed).then(String::new),
        category_id: Some(form.category.map(|c| c.to_string()).unwrap_or_default()),
        lists,
        user_limit: voice
            .filter(|v| v.value.limit != v.initial.limit)
            .and_then(|v| v.value.user_limit()),
        audio_quality: voice
            .filter(|v| v.value.quality != v.initial.quality)
            .map(|v| v.value.quality),
        topic,
        content_warning: (warning.value != warning.initial)
            .then(|| warning.value.map_or("", ContentWarning::code))
            .map(str::to_owned),
        require_tag: form.tags.require_patch().filter(|_| forum),
    };
    app.client.update_channel(form.server, channel, patch);
    if let Some((afk, saved)) = form.afk {
        if afk.on != saved.on {
            let to = afk.on.then_some(channel);
            app.client.set_afk_channel(form.server, to);
        }
        if afk.on && afk.after != saved.after {
            app.client.set_afk_timeout(form.server, afk.after);
        }
    }
    true
}

/// Draws the category dialog; false once it is to close.
pub(super) fn category(ui: &mut Ui, app: &mut AppCtx, form: &mut CategoryForm) -> bool {
    let ctx = ui.ctx().clone();
    // A server left meanwhile takes its dialog along.
    let Some(detail) = app.client.with_state(|s| s.detail(form.server).cloned()) else {
        return false;
    };
    let edited = form.editing.is_some();
    let (title, submit) = match edited {
        true => (servers::category_edit_title(), common_texts::save()),
        false => (servers::category_create_title(), servers::form_create()),
    };
    let dirty = form.dirty();
    let pressed = Pressed::default();
    let mut done = false;
    let mut footer = |ui: &mut Ui| pressed.footer(ui, submit, edited && !dirty);
    // The channels the lists would change, offered only on edit.
    let differing: Vec<(Uuid, String)> = form.editing.map_or_else(Vec::new, |id| {
        access::differing(&detail, id, &form.access, &form.talk)
            .into_iter()
            .map(|ch| (ch.id, common::channel_tag(ch.kind, ch.name())))
            .collect()
    });
    let id = Id::unique(("category-access", form.server));
    let output = Modal::new(("category-dialog", form.opening), title)
        .dirty(dirty)
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                if edited {
                    let labels = [
                        servers::channel_tab_overview(),
                        servers::channel_access_label(),
                    ];
                    if let Some(tab) = tabs(ui, "category", &labels, form.tab) {
                        form.tab = tab;
                    }
                }
                if form.tab == 0 {
                    let field = TextField::new("category-name", &mut form.name)
                        .label(servers::form_name_label())
                        .autofocus(true)
                        .char_limit(100)
                        .error(form.error.as_deref())
                        .show(ui);
                    if field.response.changed() {
                        form.error = None;
                    }
                    if field.submitted {
                        pressed.submit.set(true);
                    }
                }
                let mut table = Table {
                    id,
                    talk: None,
                    people: false,
                    roles_href: None,
                };
                if !edited {
                    private_switch(ui, &mut form.access);
                    let private = form.access.is_some();
                    unfold(ui, id.with("private"), private, |ui| {
                        let lists = (&mut form.access, &mut form.talk);
                        access::table(ui, app, table, &detail, lists, &mut form.query);
                    });
                } else if form.tab == 1 {
                    let c = Theme::of(ui.ctx()).c;
                    text::label(ui, servers::category_access_hint(), text::UI, c.muted);
                    table.talk = Some(List::Talk);
                    let lists = (&mut form.access, &mut form.talk);
                    access::table(ui, app, table, &detail, lists, &mut form.query);
                    if !differing.is_empty() {
                        apply_offer(ui, &mut form.apply, &differing);
                    }
                } else {
                    let delete = Button::new(servers::category_delete_open()).small();
                    let own = detail
                        .categories
                        .iter()
                        .find(|c| Some(c.id) == form.editing);
                    if ui.add(delete).clicked()
                        && let Some(category) = own
                    {
                        confirm_delete_category(ui.ctx(), form.server, category);
                        done = true;
                    }
                }
            },
            Some(&mut footer),
        );
    if pressed.submit.get() && !done {
        done = save_category(app, &detail, form, &differing);
    }
    !(output.close_requested || pressed.cancel.get() || done)
}

fn save_category(
    app: &AppCtx,
    detail: &ServerDetail,
    form: &mut CategoryForm,
    differing: &[(Uuid, String)],
) -> bool {
    if let Some(code) = rules::validate_name(&form.name) {
        form.error = Some(rules::field_message("name", code));
        form.tab = 0;
        return false;
    }
    let name = form.name.trim().to_owned();
    // A list goes when it changed, with its flag; a new category's when it
    // is not everyone (GEL-99).
    let lists = access::category_request(
        Edit {
            initial: Some(&form.initial_access),
            value: &form.access,
        },
        Edit {
            initial: Some(&form.initial_talk),
            value: &form.talk,
        },
        detail,
    );
    let Some(id) = form.editing else {
        let new = CategoryPatch {
            name: Some(name),
            ..lists
        };
        app.client.create_category(form.server, new);
        return true;
    };
    let renamed = name != form.initial_name;
    let starter = detail
        .categories
        .iter()
        .any(|c| c.id == id && c.starter_key.is_some());
    let patch = CategoryPatch {
        name: renamed.then_some(name),
        starter_key: (starter && renamed).then(String::new),
        ..lists
    };
    let apply: Vec<Uuid> = match form.apply {
        true => differing.iter().map(|(id, _)| *id).collect(),
        false => Vec::new(),
    };
    let patch = (patch != CategoryPatch::default()).then_some(patch);
    if patch.is_some() || !apply.is_empty() {
        app.client.update_category(form.server, id, patch, apply);
    }
    true
}

/// "Auch auf {n} Kanäle übertragen" (GEL-95): a checkbox, and under it the
/// names of the channels it applies to.
fn apply_offer(ui: &mut Ui, apply: &mut bool, channels: &[(Uuid, String)]) {
    const BOX: f32 = 20.0;
    let c = Theme::of(ui.ctx()).c;
    let label = servers::category_apply(channels.len() as u64);
    let names: Vec<&str> = channels.iter().map(|(_, name)| name.as_str()).collect();
    let names = names.join(", ");
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S1;
        let indent = BOX + space::S2;
        let width = ui.available_width();
        let block = Block::wrapped(ui, &label, text::UI, c.text, width - indent);
        let size = vec2(width, block.height().max(BOX));
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let hit = ui.interact(row, Id::unique("category-apply-label"), Sense::CLICK);
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit.clicked() {
            *apply = !*apply;
        }
        let check = Rect::from_min_size(row.min, Vec2::splat(BOX));
        controls::place(ui, UiBuilder::new().max_rect(check), |ui| {
            ui.add(Checkbox::new(apply).label(&label));
        });
        block.paint(ui.painter(), pos2(row.left() + indent, row.top()));
        controls::indented(ui, indent, |ui| {
            let width = ui.available_width();
            let block = Block::wrapped(ui, &names, text::META, c.muted, width);
            crate::widgets::announce(&text::show(ui, &block), egui::Role::Label, &names);
        });
    });
}

/// What the open dialog says about a channel that is not there yet.
pub(super) fn open_draft(ctx: &egui::Context, server: Uuid) -> Option<new_channel::Draft> {
    state::with(ctx, |s| match &s.dialog {
        Some(Dialog::Channel(form)) if form.server == server => form.draft(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::slug;

    #[test]
    fn slugs() {
        assert_eq!(slug("Mein  Kanal_neu"), "mein-kanal-neu");
        assert_eq!(slug("#spiele"), "spiele");
    }
}
