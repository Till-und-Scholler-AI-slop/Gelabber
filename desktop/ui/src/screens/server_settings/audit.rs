//! Server settings "Verlauf" (GEL-140): the server's management actions by
//! day, newest first, in pages of 50, filtered by person and kind. An entry
//! reads as one sentence from [`PHRASES`] with its time, then its changed
//! fields as lines from [`FIELDS`] and its reason.

use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    AuditChange, AuditEntry, AuditKind, AuditPage, AuditQuery, AuditValue, DirectoryLanguage,
    Permission, ServerDetail,
};
use gelabber_i18n::{Text, common, intl, server_settings as texts, servers};
use uuid::Uuid;

use super::Load;
use crate::app::AppCtx;
use crate::screens::chat::time::{day_label, format_clock, format_full};
use crate::screens::settings::controls;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Avatar, Button};

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Audit {
    actor: Option<Uuid>,
    kind: Option<AuditKind>,
    /// The pages read so far, in order.
    entries: Vec<AuditEntry>,
    /// The `before` of the next page; `None` on the last.
    next: Option<i64>,
    /// Whether the first page of the current filters came.
    loaded: bool,
    load: Load<AuditPage>,
    /// The last page asked for failed.
    failed: bool,
}

impl Audit {
    /// Asks for the page after `before` (`None`: the first).
    fn fetch(&mut self, app: &AppCtx, server: Uuid, before: Option<i64>) {
        let q = AuditQuery {
            actor: self.actor,
            kind: self.kind,
            before,
        };
        let http = app.client.http().clone();
        self.failed = false;
        self.load = Some(Pending::spawn_abortable(app.client, async move {
            http.audit(server, &q).await
        }));
    }

    /// New filters: the list starts over, a page still on its way is
    /// dropped.
    fn filter(&mut self, app: &AppCtx, server: Uuid, actor: Option<Uuid>, kind: Option<AuditKind>) {
        *self = Self {
            actor,
            kind,
            ..Self::default()
        };
        self.fetch(app, server, None);
    }
}

/// Reads the first page once the section shows, and the answers.
pub(super) fn poll_loads(app: &AppCtx, a: &mut Audit, server: Uuid, shown: bool) {
    if shown && !a.loaded && !a.failed && a.load.is_none() {
        a.fetch(app, server, None);
    }
    match poll(&mut a.load) {
        Some(Ok(page)) => {
            a.entries.extend(page.entries);
            a.next = page.next;
            a.loaded = true;
        }
        Some(Err(_)) => a.failed = true,
        None => {}
    }
}

/// The filter row, the entries and "Mehr laden".
pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    a: &mut Audit,
    detail: &ServerDetail,
    languages: &[DirectoryLanguage],
) {
    let server = detail.server.id;
    filters(ui, app, a, detail);
    ui.add_space(16.0);
    if !a.loaded {
        if a.failed {
            failed(ui, app, a, server, None);
        } else {
            controls::hint(ui, texts::audit_loading());
        }
        return;
    }
    if a.entries.is_empty() {
        let empty = if a.actor.is_some() || a.kind.is_some() {
            texts::audit_empty_filtered()
        } else {
            texts::audit_empty()
        };
        controls::hint(ui, empty);
        return;
    }
    let now = app.client.http().server_now();
    let mut day = None;
    for shown in grouped(&a.entries, languages) {
        let of = day_label(shown.at, now);
        if day.as_ref() != Some(&of) {
            ui.add_space(if day.is_some() { space::S6 } else { 0.0 });
            super::part(ui, &of);
            day = Some(of);
        }
        row(ui, app, &shown);
    }
    let Some(next) = a.next else {
        return;
    };
    ui.add_space(16.0);
    if a.failed {
        failed(ui, app, a, server, Some(next));
    } else {
        let loading = a.load.is_some();
        let label = if loading {
            texts::audit_more_loading()
        } else {
            texts::audit_more()
        };
        if ui
            .add_enabled(!loading, Button::new(label).small())
            .clicked()
        {
            a.fetch(app, server, Some(next));
        }
    }
}

/// A page that did not come, with "Erneut versuchen".
fn failed(ui: &mut Ui, app: &AppCtx, a: &mut Audit, server: Uuid, before: Option<i64>) {
    controls::hint(ui, texts::audit_load_failed());
    ui.add_space(8.0);
    if ui.add(Button::new(common::try_again()).small()).clicked() {
        a.fetch(app, server, before);
    }
}

/// Person ("Alle" and the members by name) and kind, side by side.
fn filters(ui: &mut Ui, app: &AppCtx, a: &mut Audit, detail: &ServerDetail) {
    let theme = Theme::of(ui.ctx());
    let gap = 16.0;
    let width = ((ui.available_width() - gap) / 2.0).max(0.0);
    let top = ui.cursor().min;
    let label_h = text::UI.line_px() + 6.0;

    let mut people: Vec<(String, String)> = detail
        .members
        .iter()
        .map(|m| (m.user_id.to_string(), m.name.clone()))
        .collect();
    people.sort_by_key(|(_, name)| name.to_lowercase());
    people.insert(0, (String::new(), texts::audit_filter_all().to_owned()));
    let mut actor = a.actor.map(|u| u.to_string()).unwrap_or_default();

    let kinds: Vec<(String, String)> = std::iter::once((String::new(), texts::audit_filter_all()))
        .chain(
            KINDS
                .iter()
                .map(|(k, label)| (k.as_str().to_owned(), label())),
        )
        .map(|(k, l)| (k, l.to_owned()))
        .collect();
    let mut kind = a.kind.map(|k| k.as_str().to_owned()).unwrap_or_default();

    let mut changed = false;
    for (i, (name, id, options, value)) in [
        (
            texts::audit_filter_person(),
            "audit-person",
            &people,
            &mut actor,
        ),
        (texts::audit_filter_kind(), "audit-kind", &kinds, &mut kind),
    ]
    .into_iter()
    .enumerate()
    {
        let left = top.x + i as f32 * (width + gap);
        controls::paint(ui, pos2(left, top.y), name, text::UI, theme.c.text);
        let field = Rect::from_min_size(pos2(left, top.y + label_h), vec2(width, 37.0));
        controls::place(ui, UiBuilder::new().max_rect(field), |ui| {
            let select = ui.next_auto_id();
            changed |= controls::select(ui, id, options, value);
            ui.ctx()
                .accesskit_node_builder(select, |node| node.set_label(name));
        });
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(
        top,
        vec2(2.0 * width + gap, label_h + 37.0),
    ));
    if changed {
        let actor = actor.parse().ok();
        let kind = KINDS.iter().map(|(k, _)| *k).find(|k| k.as_str() == kind);
        a.filter(app, detail.server.id, actor, kind);
    }
}

/// The kind filter's options.
const KINDS: [(AuditKind, Text); 7] = [
    (AuditKind::Member, texts::audit_kind_member),
    (AuditKind::Role, texts::audit_kind_role),
    (AuditKind::Category, texts::audit_kind_category),
    (AuditKind::Channel, texts::audit_kind_channel),
    (AuditKind::Invite, texts::audit_kind_invite),
    (AuditKind::Server, texts::audit_kind_server),
    (AuditKind::Message, texts::audit_kind_message),
];

/// What one row of the list shows: an entry, or several in a row that did
/// the same.
struct Shown<'a> {
    /// The newest one.
    entry: &'a AuditEntry,
    at: chrono::DateTime<chrono::Utc>,
    /// Whom it was done to, the last one first.
    users: Vec<&'a str>,
    said: Described,
}

/// Whether `b`, done right before `a`, is the same again: of the same
/// person, to the same thing, on the same day.
fn repeats(a: &AuditEntry, b: &AuditEntry) -> bool {
    let day = |e: &AuditEntry| e.created_at.with_timezone(&chrono::Local).date_naive();
    let of = |e: &AuditEntry| e.actor.as_ref().map(|p| p.id);
    a.action == b.action
        && of(a) == of(b)
        && a.target == b.target
        && a.reason.is_none()
        && b.reason.is_none()
        && day(a) == day(b)
}

/// The entries as rows: "Lena hat Tom, Mira und Jonas die Rolle gegeben" for
/// three, and one with every change for repeated edits.
fn grouped<'a>(entries: &'a [AuditEntry], languages: &[DirectoryLanguage]) -> Vec<Shown<'a>> {
    let mut rows: Vec<Shown<'a>> = Vec::new();
    let user = |e: &'a AuditEntry| e.user.as_ref().map(|p| p.name.as_str());
    for entry in entries {
        let said = describe(entry, None, languages);
        if let Some(row) = rows.last_mut()
            && repeats(row.entry, entry)
        {
            let plain = row.said.changes.is_empty() && said.changes.is_empty();
            // Only an edit of the thing repeats itself: a rename and the
            // like say what they did in their sentence.
            let edited = !row.said.changes.is_empty()
                && !said.changes.is_empty()
                && row.said.sentence == said.sentence;
            match user(entry) {
                Some(name) if plain && !row.users.is_empty() => {
                    if !row.users.contains(&name) {
                        row.users.push(name);
                    }
                    let names = intl::and_list(&row.users);
                    row.said = describe(row.entry, Some(&names), languages);
                    continue;
                }
                None if edited => {
                    for line in said.changes {
                        if !row.said.changes.contains(&line) {
                            row.said.changes.push(line);
                        }
                    }
                    continue;
                }
                _ => {}
            }
        }
        rows.push(Shown {
            entry,
            at: entry.created_at,
            users: user(entry).into_iter().collect(),
            said,
        });
    }
    rows
}

/// One row: the actor's picture, the sentence and at its end the time, then
/// what changed.
fn row(ui: &mut Ui, app: &AppCtx, shown: &Shown<'_>) {
    const PICTURE: f32 = 24.0;
    let e = shown.entry;
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let top = ui.cursor().min;
    let pad = space::S2;
    let indent = PICTURE + space::S3;
    let deleted = texts::audit_deleted_account();
    let picture = Rect::from_min_size(pos2(top.x, top.y + pad), egui::Vec2::splat(PICTURE));
    match &e.actor {
        Some(p) => Avatar::new(Some(p.id), &p.name)
            .image(p.avatar_url.as_deref(), app.images)
            .paint(ui, picture),
        None => Avatar::new(None, deleted).paint(ui, picture),
    }
    let time = Block::single(ui, &format_clock(shown.at), text::META, c.muted);
    let first = text::UI.line_px();
    let line = top.y + pad + (PICTURE - first) / 2.0;
    let at = pos2(
        top.x + width - time.width(),
        line + (first - time.height()) / 2.0,
    );
    time.paint(ui.painter(), at);
    let read = Rect::from_min_size(at, time.size());
    let read = ui.interact(read, Id::unique(("audit-time", e.id)), Sense::hover());
    let full = format_full(shown.at);
    crate::widgets::announce(&read, egui::Role::Label, &full);
    read.on_hover_text(full);

    let column = Rect::from_min_size(
        pos2(top.x + indent, line),
        vec2(
            (width - indent - time.width() - space::S4).max(0.0),
            f32::INFINITY,
        ),
    );
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(column)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    col.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let more = shown.said.changes.iter().chain(&shown.said.reason);
    let lines = std::iter::once((&shown.said.sentence, text::UI, c.text))
        .chain(more.map(|line| (line, text::META, c.muted)));
    let w = column.width();
    for (i, (s, style, color)) in lines.enumerate() {
        if i > 0 {
            col.add_space(space::S1);
        }
        let rect = controls::paragraph(&mut col, s, style, color, w);
        let read = col.interact(rect, Id::unique(("audit-line", e.id, i)), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, s);
    }
    let bottom = col.min_rect().bottom().max(picture.bottom()) + pad;
    ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(top.x + width, bottom)));
}

/// What an entry says.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Described {
    pub sentence: String,
    /// One line per changed field.
    pub changes: Vec<String>,
    /// "Grund: …".
    pub reason: Option<String>,
}

/// What each action says (the contract's table), keyed by `action`: its
/// sentence, and for an edit the sentence of a rename, read when the name
/// is all that changed.
const PHRASES: [(&str, Text, Option<Text>); 59] = [
    ("member.kick", texts::audit_member_kick, None),
    ("member.ban", texts::audit_member_ban, None),
    ("member.unban", texts::audit_member_unban, None),
    ("member.prune", texts::audit_member_prune, None),
    ("member.timeout", texts::audit_member_timeout, None),
    (
        "member.timeout_lift",
        texts::audit_member_timeout_lift,
        None,
    ),
    // A moderator took a member's nickname in the server away (GEL-91).
    (
        "member.nickname_reset",
        texts::audit_member_nickname_reset,
        None,
    ),
    (
        "member.voice_disconnect",
        texts::audit_member_voice_disconnect,
        None,
    ),
    ("member.voice_move", texts::audit_member_voice_move, None),
    ("member.voice_mute", texts::audit_member_voice_mute, None),
    (
        "member.voice_unmute",
        texts::audit_member_voice_unmute,
        None,
    ),
    (
        "member.voice_deafen",
        texts::audit_member_voice_deafen,
        None,
    ),
    (
        "member.voice_undeafen",
        texts::audit_member_voice_undeafen,
        None,
    ),
    ("role.create", texts::audit_role_create, None),
    (
        "role.update",
        texts::audit_role_update,
        Some(texts::audit_role_rename),
    ),
    ("role.delete", texts::audit_role_delete, None),
    ("role.reorder", texts::audit_role_reorder, None),
    ("role.assign", texts::audit_role_assign, None),
    ("role.unassign", texts::audit_role_unassign, None),
    ("category.create", texts::audit_category_create, None),
    (
        "category.update",
        texts::audit_category_update,
        Some(texts::audit_category_rename),
    ),
    ("category.sync", texts::audit_category_sync, None),
    ("category.move", texts::audit_category_move, None),
    ("category.delete", texts::audit_category_delete, None),
    ("channel.create", texts::audit_channel_create, None),
    (
        "channel.update",
        texts::audit_channel_update,
        Some(texts::audit_channel_rename),
    ),
    ("channel.move", texts::audit_channel_move, None),
    ("channel.delete", texts::audit_channel_delete, None),
    (
        "channel.post_delete",
        texts::audit_channel_post_delete,
        None,
    ),
    ("invite.create", texts::audit_invite_create, None),
    ("invite.revoke", texts::audit_invite_revoke, None),
    (
        "server.update",
        texts::audit_server_update,
        Some(texts::audit_server_rename),
    ),
    ("server.icon", texts::audit_server_icon, None),
    ("server.icon_remove", texts::audit_server_icon_remove, None),
    ("server.banner", texts::audit_server_banner, None),
    (
        "server.banner_remove",
        texts::audit_server_banner_remove,
        None,
    ),
    ("server.emoji_add", texts::audit_server_emoji_add, None),
    (
        "server.emoji_rename",
        texts::audit_server_emoji_update,
        Some(texts::audit_server_emoji_rename),
    ),
    (
        "server.emoji_delete",
        texts::audit_server_emoji_delete,
        None,
    ),
    ("server.bot_create", texts::audit_server_bot_create, None),
    (
        "server.bot_update",
        texts::audit_server_bot_update,
        Some(texts::audit_server_bot_rename),
    ),
    ("server.bot_token", texts::audit_server_bot_token, None),
    ("server.bot_delete", texts::audit_server_bot_delete, None),
    (
        "server.webhook_create",
        texts::audit_server_webhook_create,
        None,
    ),
    (
        "server.webhook_update",
        texts::audit_server_webhook_update,
        Some(texts::audit_server_webhook_rename),
    ),
    (
        "server.webhook_token",
        texts::audit_server_webhook_token,
        None,
    ),
    (
        "server.webhook_delete",
        texts::audit_server_webhook_delete,
        None,
    ),
    ("server.transfer", texts::audit_server_transfer, None),
    (
        "server.template_create",
        texts::audit_server_template_create,
        None,
    ),
    (
        "server.template_sync",
        texts::audit_server_template_sync,
        None,
    ),
    (
        "server.template_delete",
        texts::audit_server_template_delete,
        None,
    ),
    ("server.listing", texts::audit_server_listing, None),
    ("server.safety", texts::audit_server_safety, None),
    (
        "server.whiteboard_clear",
        texts::audit_server_whiteboard_clear,
        None,
    ),
    (
        "message.reaction_remove",
        texts::audit_message_reaction_remove,
        None,
    ),
    (
        "message.reaction_clear",
        texts::audit_message_reaction_clear,
        None,
    ),
    ("server.joins_pause", texts::audit_server_joins_pause, None),
    (
        "server.rules_ask_again",
        texts::audit_server_rules_ask_again,
        None,
    ),
    (
        "server.joins_resume",
        texts::audit_server_joins_resume,
        None,
    ),
];

/// How a changed field's values read.
#[derive(Clone, Copy)]
enum Shape {
    /// "old → new".
    Value,
    /// A set of names: what was added and what was taken away.
    Set,
    /// [`Shape::Set`] of permission names, read by their labels.
    Permissions,
    /// The listing's join mode, read by its label.
    JoinMode,
    /// The listing's language, read by its name.
    Language,
    /// A colour, read by its name in the palette.
    Color,
    /// The listing's topic (GEL-168), read by its name.
    Topic,
    /// A server's default notification level (GEL-203), read by the
    /// level's name.
    NotifyLevel,
    /// A choice of the Safety section, read by its label (GEL-157): the
    /// waiting period in minutes, the account age in days.
    Minutes,
    Days,
    /// A voice channel's audio quality (GEL-158), read by its name.
    AudioQuality,
    /// A channel's content warning (GEL-264), read by its label.
    ContentWarning,
    /// Seconds read as minutes: the time until AFK (GEL-198).
    Seconds,
    /// Only that it changed, without its values (GEL-156).
    Changed,
}

/// Each changed field's label and shape, in the order the lines show; a
/// field missing here reads by its own name, after these.
const FIELDS: [(&str, Text, Shape); 47] = [
    ("name", texts::audit_field_name, Shape::Value),
    ("nickname", texts::audit_field_nickname, Shape::Value),
    ("avatar", texts::audit_field_picture, Shape::Changed),
    ("allow_mentions", texts::webhooks_mentions, Shape::Value),
    ("color", texts::audit_field_color, Shape::Color),
    ("color2", texts::audit_field_color2, Shape::Color),
    ("icon", texts::audit_field_icon, Shape::Value),
    ("category", texts::audit_field_category, Shape::Value),
    ("user_limit", texts::audit_field_user_limit, Shape::Value),
    (
        "audio_quality",
        texts::audit_field_audio_quality,
        Shape::AudioQuality,
    ),
    (
        "channel_topic",
        servers::channel_topic_label,
        Shape::Changed,
    ),
    (
        "content_warning",
        servers::channel_warning_label,
        Shape::ContentWarning,
    ),
    ("adult", texts::adult_label, Shape::Value),
    ("accent", texts::accent_label, Shape::Color),
    (
        "permissions",
        texts::audit_field_permissions,
        Shape::Permissions,
    ),
    ("hoist", texts::audit_field_hoist, Shape::Value),
    ("mentionable", texts::audit_field_mentionable, Shape::Value),
    (
        "self_assignable",
        texts::audit_field_self_assignable,
        Shape::Value,
    ),
    ("order", texts::audit_field_order, Shape::Value),
    ("limited", texts::audit_field_limited, Shape::Value),
    ("roles", texts::audit_field_roles, Shape::Set),
    (
        "send_limited",
        texts::audit_field_send_limited,
        Shape::Value,
    ),
    ("send_roles", texts::audit_field_send_roles, Shape::Set),
    ("members", texts::audit_field_members, Shape::Set),
    // A forum's (GEL-272).
    ("tags", gelabber_i18n::forums::tags_label, Shape::Set),
    (
        "require_tag",
        gelabber_i18n::forums::tags_require,
        Shape::Value,
    ),
    ("listed", texts::audit_field_listed, Shape::Value),
    ("description", texts::audit_field_description, Shape::Value),
    ("language", texts::audit_field_language, Shape::Language),
    ("topic", texts::audit_field_topic, Shape::Topic),
    ("join_mode", texts::audit_field_join_mode, Shape::JoinMode),
    ("join_approval", texts::approval_label, Shape::Value),
    (
        "request_prompt",
        texts::audit_field_request_prompt,
        Shape::Value,
    ),
    (
        "message_required",
        texts::audit_field_message_required,
        Shape::Value,
    ),
    ("tag", texts::audit_field_tag, Shape::Value),
    ("tag_emoji", texts::audit_field_tag_emoji, Shape::Value),
    (
        "mention_limit",
        texts::audit_field_mention_limit,
        Shape::Value,
    ),
    (
        "blocked_name_words",
        texts::audit_field_blocked_name_words,
        Shape::Set,
    ),
    (
        "wait_minutes",
        texts::audit_field_wait_minutes,
        Shape::Minutes,
    ),
    (
        "min_account_age_days",
        texts::audit_field_min_account_age_days,
        Shape::Days,
    ),
    (
        "default_notify_level",
        texts::audit_field_default_notify_level,
        Shape::NotifyLevel,
    ),
    ("afk_channel", texts::afk_channel_label, Shape::Value),
    ("afk_timeout_s", texts::afk_time_label, Shape::Seconds),
    ("system_channel", texts::welcome_label, Shape::Value),
    ("welcome_text", texts::welcome_text_label, Shape::Changed),
    ("rules_text", servers::rules_label, Shape::Changed),
    ("rules_required", texts::rules_required_label, Shape::Value),
];

/// The changed field that holds a timeout's end.
const TIMEOUT_UNTIL: &str = "timeout_until";
/// The changed fields of a pause of every way in (GEL-157): its end
/// (`null`: until resumed) and whether it covers direct messages.
const PAUSED_UNTIL: &str = "joins_paused_until";
const DMS_PAUSED: &str = "dms_paused";

/// The sentence, the change lines and the reason of `e`; `users` in place of
/// the one it names.
pub(super) fn describe(
    e: &AuditEntry,
    users: Option<&str>,
    languages: &[DirectoryLanguage],
) -> Described {
    let deleted = texts::audit_deleted_account();
    let name = |p: &Option<gelabber_client::AuditPerson>| {
        p.as_ref().map_or(deleted, |p| p.name.as_str()).to_owned()
    };
    let actor = name(&e.actor);
    let target = e.target.as_ref().map_or("", |t| t.name.as_str());
    let user = match users {
        Some(users) => users.to_owned(),
        // A webhook is nobody's account.
        None if e.action.starts_with("server.webhook_") => target.to_owned(),
        None => name(&e.user),
    };
    let changes = e.changes.as_ref();
    // A timeout's end (GEL-113) and a pause's end and reach (GEL-157) are
    // in their sentence, not lines of their own.
    let new = |field: &str| changes.and_then(|c| c.get(field)?.new.as_ref());
    let end = |field: &str| match new(field) {
        Some(AuditValue::Text(end)) => {
            Some(end.parse::<chrono::DateTime<chrono::Utc>>().map_or_else(
                |_| end.clone(),
                crate::screens::settings::feedback::message_time,
            ))
        }
        _ => None,
    };
    let pause = e.action == "server.joins_pause";
    // The fields its sentence says; the first is the end.
    let in_sentence: &[&str] = match e.action.as_str() {
        "member.timeout" => &[TIMEOUT_UNTIL],
        "server.joins_pause" => &[PAUSED_UNTIL, DMS_PAUSED],
        _ => &[],
    };
    let until = in_sentence
        .first()
        .and_then(|field| end(field))
        .unwrap_or_default();
    // A pause's sentence says whether it ends and whether it covers direct
    // messages.
    let paused = pause.then(|| {
        let dms = new(DMS_PAUSED) == Some(&AuditValue::Bool(true));
        match (until.is_empty(), dms) {
            (false, false) => texts::audit_server_joins_pause(),
            (false, true) => texts::audit_server_joins_pause_dms(),
            (true, false) => texts::audit_server_joins_pause_open(),
            (true, true) => texts::audit_server_joins_pause_open_dms(),
        }
    });
    let shown = |field: &str| !in_sentence.contains(&field);
    let renamed = changes.and_then(|c| match (c.len(), c.get("name")) {
        (
            1,
            Some(AuditChange {
                old: Some(AuditValue::Text(old)),
                new: Some(AuditValue::Text(new)),
            }),
        ) => Some((old.as_str(), new.as_str())),
        _ => None,
    });
    let phrase = PHRASES.iter().find(|(action, _, _)| *action == e.action);
    let (template, lines) = match (phrase, renamed) {
        (Some((_, _, Some(rename))), Some(_)) => (rename(), Vec::new()),
        (Some((_, says, _)), _) => (says(), change_lines(changes, languages, shown)),
        (None, _) => (
            texts::audit_unknown(),
            change_lines(changes, languages, shown),
        ),
    };
    // A media channel's post may have no title (GEL-276).
    let untitled = (e.action == "channel.post_delete" && target.is_empty())
        .then(texts::audit_channel_post_delete_untitled);
    let template = paused.or(untitled).unwrap_or(template);
    let (old, new) = renamed.unwrap_or_default();
    let sentence = fill(
        template,
        &[
            ("actor", &actor),
            ("user", &user),
            ("target", target),
            ("old", old),
            ("new", new),
            ("until", &until),
        ],
    );
    Described {
        sentence,
        changes: lines,
        reason: e.reason.as_deref().map(texts::audit_reason),
    }
}

/// One line per changed field that is `shown`: those [`FIELDS`] knows in
/// its order, then the others by name.
fn change_lines(
    changes: Option<&std::collections::BTreeMap<String, AuditChange>>,
    languages: &[DirectoryLanguage],
    shown: impl Fn(&str) -> bool,
) -> Vec<String> {
    let Some(changes) = changes else {
        return Vec::new();
    };
    let known = FIELDS.iter().filter_map(|(field, label, shape)| {
        changes
            .get(*field)
            .map(|change| change_line(label(), *shape, change, languages))
    });
    let unknown = changes
        .iter()
        .filter(|(field, _)| !FIELDS.iter().any(|(f, _, _)| f == field) && shown(field))
        .map(|(field, change)| change_line(field, Shape::Value, change, languages));
    known.chain(unknown).collect()
}

/// "Farbe: #ff0000 → #00ff00", "Berechtigungen: +Kanäle verwalten,
/// −Mitglieder moderieren".
fn change_line(
    label: &str,
    shape: Shape,
    change: &AuditChange,
    languages: &[DirectoryLanguage],
) -> String {
    if let Shape::Changed = shape {
        return texts::audit_changed(label);
    }
    let set = |name: fn(&str) -> String| -> Option<String> {
        let (Some(AuditValue::List(old)), Some(AuditValue::List(new))) = (&change.old, &change.new)
        else {
            return None;
        };
        let added = new
            .iter()
            .filter(|n| !old.contains(n))
            .map(|n| format!("+{}", name(n)));
        let removed = old
            .iter()
            .filter(|o| !new.contains(o))
            .map(|o| format!("\u{2212}{}", name(o)));
        let parts: Vec<String> = added.chain(removed).collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    };
    let diff = match shape {
        Shape::Set => set(str::to_owned),
        Shape::Permissions => set(permission_label),
        Shape::Value
        | Shape::JoinMode
        | Shape::Topic
        | Shape::Language
        | Shape::Color
        | Shape::NotifyLevel
        | Shape::Minutes
        | Shape::Days
        | Shape::Seconds
        | Shape::Changed
        | Shape::AudioQuality
        | Shape::ContentWarning => None,
    };
    let amount = |v: &Option<AuditValue>| match v {
        Some(AuditValue::Other(n)) => n.as_u64().and_then(|n| u16::try_from(n).ok()),
        _ => None,
    };
    let shown = |v: &Option<AuditValue>| match (shape, v) {
        (Shape::JoinMode, Some(AuditValue::Text(mode))) => join_mode_label(mode),
        (Shape::Topic, Some(AuditValue::Text(key))) => gelabber_i18n::discovery::topic(key)
            .unwrap_or(key)
            .to_owned(),
        (Shape::Language, Some(AuditValue::Text(code))) => languages
            .iter()
            .find(|language| language.code == *code)
            .map_or_else(|| code.clone(), |language| language.name.clone()),
        (Shape::Color, Some(AuditValue::Text(color))) => color_name(color),
        (Shape::NotifyLevel, Some(AuditValue::Text(level))) => notify_level_label(level),
        (Shape::AudioQuality, Some(AuditValue::Text(quality))) => audio_quality_label(quality),
        (Shape::ContentWarning, Some(AuditValue::Text(warning))) => match warning.as_str() {
            "spoiler" => servers::channel_warning_spoiler().to_owned(),
            "adult" => servers::channel_warning_adult().to_owned(),
            other => other.to_owned(),
        },
        (Shape::Minutes, v) if let Some(name) = amount(v).and_then(super::safety::wait_name) => {
            name.to_owned()
        }
        (Shape::Days, v) if let Some(name) = amount(v).and_then(super::safety::age_name) => {
            name.to_owned()
        }
        (Shape::Seconds, v) if let Some(seconds) = amount(v) => {
            texts::afk_minutes(u32::from(seconds) / 60)
        }
        (_, v) => value(v),
    };
    // Where there was nothing, or a switch had the other value, the new
    // value says it all.
    let nothing = |v: &Option<AuditValue>| match v {
        None | Some(AuditValue::Bool(_)) => true,
        Some(AuditValue::Text(s)) => s.is_empty(),
        Some(AuditValue::List(l)) => l.is_empty(),
        Some(AuditValue::Other(_)) => false,
    };
    let text = diff.unwrap_or_else(|| {
        let new = shown(&change.new);
        if nothing(&change.old) {
            new
        } else {
            format!("{} \u{2192} {new}", shown(&change.old))
        }
    });
    format!("{label}: {text}")
}

/// A value as a line shows it.
fn value(v: &Option<AuditValue>) -> String {
    match v {
        None => texts::audit_none().to_owned(),
        Some(AuditValue::Bool(true)) => texts::audit_on().to_owned(),
        Some(AuditValue::Bool(false)) => texts::audit_off().to_owned(),
        Some(AuditValue::Text(s)) if s.is_empty() => texts::audit_none().to_owned(),
        Some(AuditValue::Text(s)) => s.clone(),
        Some(AuditValue::List(l)) if l.is_empty() => texts::audit_none().to_owned(),
        Some(AuditValue::List(l)) => l.join(", "),
        Some(AuditValue::Other(v)) => v.to_string(),
    }
}

/// A permission by its label in the roles editor; an unknown one by its
/// name.
fn permission_label(name: &str) -> String {
    serde_json::from_value::<Permission>(serde_json::Value::String(name.to_owned()))
        .ok()
        .and_then(|p| super::roles::PERMISSIONS.iter().find(|(q, _, _)| *q == p))
        .map_or_else(|| name.to_owned(), |(_, label, _)| label().to_owned())
}

/// A role's or the server's colour by its name where it is one of the
/// palette, else as it is.
fn color_name(hex: &str) -> String {
    let named = gelabber_client::RoleColor::PALETTE
        .into_iter()
        .find(|color| color.hex().is_some_and(|of| format!("#{of:06x}") == *hex));
    named.map_or_else(
        || hex.to_owned(),
        |color| super::roles::color_name(color).to_owned(),
    )
}

/// "Offen" or "Auf Anfrage"; an unknown mode by its value.
fn join_mode_label(mode: &str) -> String {
    match mode {
        "open" => texts::directory_join_open().to_owned(),
        "request" => texts::directory_join_request().to_owned(),
        other => other.to_owned(),
    }
}

/// "Standard", "Hoch" or "Musik"; an unknown quality by its value.
fn audio_quality_label(quality: &str) -> String {
    match quality {
        "standard" => servers::channel_quality_standard().to_owned(),
        "high" => servers::channel_quality_high().to_owned(),
        "music" => servers::channel_quality_music().to_owned(),
        other => other.to_owned(),
    }
}

/// "Alle Nachrichten" or "Nur @Erwähnungen"; an unknown level by its value.
fn notify_level_label(level: &str) -> String {
    use gelabber_i18n::notifications as levels;
    match level {
        "all" => levels::level_all().to_owned(),
        "mentions" => levels::level_mentions().to_owned(),
        other => other.to_owned(),
    }
}

/// `template` with each `{key}` of `values` put in, in one pass: a name
/// that itself holds `{user}` stays as it is.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let hit = after.find('}').and_then(|end| {
            let key = &after[..end];
            values
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (end, *v))
        });
        match hit {
            Some((end, v)) => {
                out.push_str(v);
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(v: serde_json::Value) -> AuditEntry {
        let mut base = json!({
            "id": 1, "action": "channel.update",
            "actor": {"id": Uuid::from_u128(1), "name": "Ada", "avatar_url": null},
            "user": null, "target": null, "changes": null, "reason": null,
            "created_at": "2026-12-16T10:00:00Z"
        });
        for (k, val) in v.as_object().unwrap() {
            base[k] = val.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    fn lines(e: &AuditEntry) -> (String, Vec<String>, Option<String>) {
        let d = describe(e, None, &[]);
        (d.sentence, d.changes, d.reason)
    }

    /// A rename alone reads as one sentence, in either language.
    #[test]
    fn a_rename_is_one_sentence() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "target": {"id": Uuid::from_u128(5), "name": "chat"},
            "changes": {"name": {"old": "allgemein", "new": "chat"}}
        }));
        assert_eq!(
            lines(&e),
            ("Ada hat #allgemein in #chat umbenannt".into(), vec![], None)
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            describe(&e, None, &[]).sentence,
            "Ada renamed #allgemein to #chat"
        );
    }

    /// The listing's topic reads by its name (GEL-168).
    #[test]
    fn a_topic_reads_by_its_name() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.listing",
            "changes": {"topic": {"old": "other", "new": "music"}}
        }));
        assert_eq!(lines(&e).1, ["Thema: Sonstiges → Musik"]);
    }

    /// The server's own emoji (GEL-349).
    #[test]
    fn the_emoji_actions_read() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let said = |action: &str, changes: serde_json::Value| {
            lines(&entry(json!({
                "action": action,
                "target": {"id": Uuid::from_u128(5), "name": "fest"},
                "changes": changes
            })))
            .0
        };
        assert_eq!(
            said("server.emoji_add", json!({})),
            "Ada hat das Emoji fest hinzugefügt"
        );
        assert_eq!(
            said(
                "server.emoji_rename",
                json!({"name": {"old": "party", "new": "fest"}})
            ),
            "Ada hat das Emoji party in fest umbenannt"
        );
        assert_eq!(
            said("server.emoji_delete", json!({})),
            "Ada hat das Emoji fest gelöscht"
        );
    }

    /// An edit of more than the name: "changed" and one line per field,
    /// permissions as added and taken away by their labels, an unknown
    /// field by its name.
    #[test]
    fn an_edit_lists_its_fields() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "role.update",
            "target": {"id": Uuid::from_u128(5), "name": "Mods"},
            "changes": {
                "zeta": {"old": 1, "new": 2},
                "permissions": {
                    "old": ["moderate_members", "send_messages", "fly"],
                    "new": ["send_messages", "manage_channels", "fly"]
                },
                "color": {"old": "#ff0000", "new": null},
                "name": {"old": "Mod", "new": "Mods"},
                "hoist": {"old": false, "new": true}
            }
        }));
        assert_eq!(
            lines(&e),
            (
                "Ada hat die Rolle „Mods“ geändert".into(),
                vec![
                    "Name: Mod \u{2192} Mods".into(),
                    "Farbe: #ff0000 \u{2192} keine".into(),
                    "Berechtigungen: +Kanäle verwalten, \u{2212}Mitglieder moderieren".into(),
                    "Getrennt anzeigen: an".into(),
                    "zeta: 1 \u{2192} 2".into(),
                ],
                None
            )
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            describe(&e, None, &[]).changes[2],
            "Permissions: +Manage channels, \u{2212}Moderate members"
        );
    }

    /// A spam limit is a number; the blocked words read as added and
    /// removed.
    #[test]
    fn a_safety_change_lists_the_limit_and_the_words() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.safety",
            "changes": {
                "mention_limit": {"old": null, "new": 20},
                "blocked_name_words": {"old": ["bo"], "new": ["bo", "spam"]}
            }
        }));
        assert_eq!(
            lines(&e),
            (
                "Ada hat die Sicherheitseinstellungen geändert".into(),
                vec![
                    "Erwähnungen pro Nachricht: 20".into(),
                    "Gesperrte Wörter in Namen: +spam".into(),
                ],
                None
            )
        );
    }

    /// GEL-158: a voice channel's user limit and audio quality, by its name.
    #[test]
    fn a_voice_channels_settings_read_in_words() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "channel.update",
            "changes": {
                "user_limit": {"old": null, "new": 5},
                "audio_quality": {"old": "standard", "new": "music"}
            }
        }));
        assert_eq!(
            describe(&e, None, &[]).changes,
            [
                "Benutzerlimit: 5",
                "Audioqualität: Standard, 128 kbit/s \u{2192} Musik, 256 kbit/s"
            ]
        );
    }

    /// GEL-198: the AFK channel by its name, the time in minutes.
    #[test]
    fn the_afk_settings_read_in_words() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.update",
            "changes": {
                "afk_channel": {"old": null, "new": "Pause"},
                "afk_timeout_s": {"old": 900, "new": 1800}
            }
        }));
        assert_eq!(
            describe(&e, None, &[]).changes,
            [
                "AFK-Kanal: Pause",
                "Zeit bis AFK: 15 Minuten \u{2192} 30 Minuten"
            ]
        );
    }

    /// GEL-156: that the text changed, not what it said.
    #[test]
    fn the_welcome_text_reads_as_changed() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.update",
            "changes": {"welcome_text": {"old": null, "new": null}}
        }));
        assert_eq!(
            describe(&e, None, &[]).changes,
            ["Willkommenstext geändert"]
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(describe(&e, None, &[]).changes, ["Welcome text changed"]);
    }

    /// GEL-272: a deleted post by its title and author, a forum's tags as
    /// added and removed.
    #[test]
    fn a_forums_entries_read_in_words() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let deleted = entry(json!({
            "action": "channel.post_delete",
            "user": {"id": Uuid::from_u128(2), "name": "Bo", "avatar_url": null},
            "target": {"id": Uuid::from_u128(5), "name": "Mein Mikrofon knackt"}
        }));
        assert_eq!(
            describe(&deleted, None, &[]).sentence,
            "Ada hat den Beitrag „Mein Mikrofon knackt“ von Bo gelöscht"
        );
        let untitled = entry(json!({
            "action": "channel.post_delete",
            "user": {"id": Uuid::from_u128(2), "name": "Bo", "avatar_url": null},
            "target": {"id": Uuid::from_u128(5), "name": ""}
        }));
        assert_eq!(
            describe(&untitled, None, &[]).sentence,
            "Ada hat einen Beitrag ohne Titel von Bo gelöscht"
        );
        let changed = entry(json!({
            "action": "channel.update",
            "changes": {
                "require_tag": {"old": false, "new": true},
                "tags": {"old": ["Frage", "Idee"], "new": ["Frage", "🐛 Fehler"]}
            }
        }));
        assert_eq!(
            describe(&changed, None, &[]).changes,
            [
                "Tags: +🐛 Fehler, \u{2212}Idee",
                "Neue Beiträge brauchen einen Tag: an"
            ]
        );
    }

    /// GEL-186: likewise a channel's topic.
    #[test]
    fn a_channels_topic_reads_as_changed() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "channel.update",
            "changes": {"channel_topic": {"old": null, "new": null}}
        }));
        assert_eq!(describe(&e, None, &[]).changes, ["Thema geändert"]);
    }

    /// GEL-264: a channel's content warning by its label, an 18+ server as
    /// switched.
    #[test]
    fn content_warnings_read_by_their_labels() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "channel.update",
            "changes": {"content_warning": {"old": "spoiler", "new": "adult"}}
        }));
        assert_eq!(lines(&e).1, ["Inhaltswarnung: Spoiler → 18+"]);
        let e = entry(json!({
            "action": "server.update",
            "changes": {"adult": {"old": false, "new": true}}
        }));
        assert_eq!(lines(&e).1, ["18+-Server: an"]);
    }

    /// GEL-160: the rules' text likewise, the requirement by its state.
    #[test]
    fn the_rules_read_as_changed_and_their_requirement_as_switched() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.update",
            "changes": {
                "rules_text": {"old": null, "new": null},
                "rules_required": {"old": false, "new": true}
            }
        }));
        let mut said = describe(&e, None, &[]).changes;
        said.sort();
        assert_eq!(
            said,
            ["Regeln geändert", "Regeln müssen akzeptiert werden: an"]
        );
    }

    /// GEL-138: the channel of the welcome messages by its name.
    #[test]
    fn the_welcome_messages_channel_reads_by_its_name() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.update",
            "changes": {"system_channel": {"old": "allgemein", "new": null}}
        }));
        assert_eq!(
            describe(&e, None, &[]).changes,
            ["Willkommensnachrichten: allgemein \u{2192} keine"]
        );
    }

    /// GEL-203: the default notification level reads by the levels' names.
    #[test]
    fn a_default_level_change_reads_by_the_level_names() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.update",
            "changes": {"default_notify_level": {"old": "all", "new": "mentions"}}
        }));
        assert_eq!(
            lines(&e),
            (
                "Ada hat die Servereinstellungen geändert".into(),
                vec![
                    "Standard-Benachrichtigungen: Alle Nachrichten \u{2192} Nur @Erwähnungen"
                        .into()
                ],
                None
            )
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            describe(&e, None, &[]).changes,
            ["Default notifications: All messages \u{2192} Only @mentions"]
        );
    }

    /// A newer server's action falls back to a generic sentence, its
    /// changes still listed.
    #[test]
    fn an_unknown_action_still_reads() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "emoji.create",
            "changes": {"name": {"old": null, "new": "party"}}
        }));
        assert_eq!(
            lines(&e),
            (
                "Ada hat etwas geändert".into(),
                vec!["Name: party".into()],
                None
            )
        );
    }

    /// Deleted accounts read as "Gelöschtes Konto"; a ban says its reason.
    #[test]
    fn deleted_accounts_and_the_reason() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "member.ban", "actor": null, "user": null, "reason": "Spam"
        }));
        assert_eq!(
            lines(&e),
            (
                "Gelöschtes Konto hat Gelöschtes Konto gesperrt".into(),
                vec![],
                Some("Grund: Spam".into())
            )
        );
        let e = entry(json!({
            "action": "role.assign",
            "user": {"id": Uuid::from_u128(2), "name": "Bob {actor}", "avatar_url": null},
            "target": {"id": Uuid::from_u128(5), "name": "Mods"}
        }));
        assert_eq!(
            describe(&e, None, &[]).sentence,
            "Ada hat Bob {actor} die Rolle „Mods“ gegeben"
        );
    }

    /// A webhook is nobody's account: its own name says which one.
    #[test]
    fn a_webhook_is_called_by_its_name() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.webhook_create", "user": null,
            "target": {"id": Uuid::from_u128(5), "name": "Wetterdienst"}
        }));
        assert_eq!(
            describe(&e, None, &[]).sentence,
            "Ada hat den Webhook Wetterdienst erstellt"
        );
    }

    /// GEL-113: a timeout says until when in its sentence, in local time,
    /// with its reason; a lifted one names whose it was.
    #[test]
    fn a_timeout_says_its_end() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let end = "2026-12-17T09:30:00Z";
        let local = crate::screens::settings::feedback::message_time(end.parse().unwrap());
        let bob = json!({"id": Uuid::from_u128(2), "name": "Bob", "avatar_url": null});
        let e = entry(json!({
            "action": "member.timeout", "user": bob, "reason": "Spam",
            "changes": {"timeout_until": {"old": null, "new": end}}
        }));
        assert_eq!(
            lines(&e),
            (
                format!("Ada hat Bob eine Auszeit bis {local} gegeben"),
                vec![],
                Some("Grund: Spam".into())
            )
        );
        let lifted = entry(json!({"action": "member.timeout_lift", "user": bob}));
        assert_eq!(
            lines(&lifted),
            (
                "Ada hat die Auszeit von Bob aufgehoben".into(),
                vec![],
                None
            )
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let local = crate::screens::settings::feedback::message_time(end.parse().unwrap());
        assert_eq!(
            describe(&e, None, &[]).sentence,
            format!("Ada gave Bob a timeout until {local}")
        );
        assert_eq!(
            describe(&lifted, None, &[]).sentence,
            "Ada lifted Bob’s timeout"
        );
    }

    /// GEL-91: a nickname a moderator reset names whose it was, and the
    /// nickname it was.
    #[test]
    fn a_reset_nickname_names_whose_it_was() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let bob = json!({"id": Uuid::from_u128(2), "name": "Bob", "avatar_url": null});
        let e = entry(json!({
            "action": "member.nickname_reset", "user": bob,
            "changes": {"nickname": {"old": "Bobby", "new": null}}
        }));
        let d = describe(&e, None, &[]);
        assert_eq!(d.sentence, "Ada hat den Spitznamen von Bob zurückgesetzt");
        assert_eq!(d.changes.len(), 1);
        assert!(
            d.changes[0].starts_with("Spitzname: Bobby"),
            "{:?}",
            d.changes
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(describe(&e, None, &[]).sentence, "Ada reset Bob’s nickname");
    }

    /// GEL-149: a reaction a moderator took off names whose it was and its
    /// emoji; clearing an emoji names only the emoji.
    #[test]
    fn reactions_taken_off_name_the_emoji() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let bob = json!({"id": Uuid::from_u128(2), "name": "Bob", "avatar_url": null});
        let target = json!({"id": Uuid::from_u128(5), "name": "👍"});
        let one = entry(json!({
            "action": "message.reaction_remove", "user": bob, "target": target
        }));
        let all = entry(json!({"action": "message.reaction_clear", "target": target}));
        assert_eq!(
            lines(&one),
            (
                "Ada hat die Reaktion 👍 von Bob entfernt".into(),
                vec![],
                None
            )
        );
        assert_eq!(
            lines(&all),
            ("Ada hat alle Reaktionen 👍 entfernt".into(), vec![], None)
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            describe(&one, None, &[]).sentence,
            "Ada removed Bob’s 👍 reaction"
        );
        assert_eq!(
            describe(&all, None, &[]).sentence,
            "Ada removed all 👍 reactions"
        );
    }

    /// GEL-157: a pause of every way in says until when in its sentence,
    /// or that it runs until resumed, and whether it covers direct
    /// messages; resuming says so.
    #[test]
    fn a_pause_of_joins_says_its_end() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let end = "2026-12-17T09:30:00Z";
        let local = crate::screens::settings::feedback::message_time(end.parse().unwrap());
        let pause = |until: serde_json::Value, dms: bool| {
            entry(json!({
                "action": "server.joins_pause",
                "changes": {
                    "joins_paused_until": {"old": null, "new": until},
                    "dms_paused": {"old": false, "new": dms}
                }
            }))
        };
        assert_eq!(
            lines(&pause(json!(end), false)),
            (
                format!("Ada hat Beitritte bis {local} pausiert"),
                vec![],
                None
            )
        );
        assert_eq!(
            lines(&pause(serde_json::Value::Null, true)),
            (
                "Ada hat Beitritte und neue Direktnachrichten pausiert, bis sie fortgesetzt werden"
                    .into(),
                vec![],
                None
            )
        );
        let resumed = entry(json!({"action": "server.joins_resume"}));
        assert_eq!(
            lines(&resumed),
            ("Ada hat Beitritte fortgesetzt".into(), vec![], None)
        );
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let local = crate::screens::settings::feedback::message_time(end.parse().unwrap());
        assert_eq!(
            describe(&pause(json!(end), true), None, &[]).sentence,
            format!("Ada paused joins and new direct messages until {local}")
        );
        assert_eq!(
            describe(&pause(serde_json::Value::Null, false), None, &[]).sentence,
            "Ada paused joins until they are resumed"
        );
        assert_eq!(describe(&resumed, None, &[]).sentence, "Ada resumed joins");
    }

    /// GEL-157: a change of the waits reads by the Safety section's labels;
    /// a value it does not offer by its number.
    #[test]
    fn the_waits_read_by_their_labels() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let e = entry(json!({
            "action": "server.safety",
            "changes": {
                "wait_minutes": {"old": null, "new": 60},
                "min_account_age_days": {"old": 7, "new": 3}
            }
        }));
        assert_eq!(
            lines(&e).1,
            [
                "Wartezeit für neue Mitglieder: 1 Stunde",
                "Mindestalter des Kontos: 7 Tage → 3",
            ]
        );
    }

    /// The section on the page: the first page, "Mehr laden" with
    /// `before`, and a kind picked asks afresh with `kind`.
    #[test]
    fn the_section_pages_and_filters() {
        use crate::app::testkit::{
            FakeApi, HOME, Reply, click, click_role, launcher, query, wait_for, wait_for_label,
            workspace,
        };
        use egui::accesskit::Role as A11y;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("audit-section");
        let api = FakeApi::start(true, |method, path, _| {
            // The audit log came with v0.20 (GEL-140).
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                    "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            // The flags stand above the log (GEL-136); an error there would
            // grow that section after the jump.
            if (method, path) == ("GET", &*format!("/servers/{HOME}/flags")) {
                return Some(Reply::json(json!({"total": 0, "flags": []})));
            }
            if !(method == "GET" && path == format!("/servers/{HOME}/audit")) {
                return workspace(method, path);
            }
            let q = query();
            let (id, name, next) = if q.contains("before=73") {
                (72, "alt", json!(null))
            } else if q.contains("kind=channel") {
                (80, "gefiltert", json!(null))
            } else if q.contains("kind=message") {
                (81, "nachrichten", json!(null))
            } else {
                (90, "chat", json!(73))
            };
            Some(Reply::json(json!({
                "entries": [{
                    "id": id, "action": "channel.create",
                    "actor": {"id": Uuid::from_u128(1), "name": "Ada", "avatar_url": null},
                    "user": null, "target": {"id": null, "name": name},
                    "changes": null, "reason": null, "created_at": "2026-12-16T10:00:00Z"
                }],
                "next": next
            })))
        });
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-protokoll"),
        );
        wait_for_label(&mut harness, "Ada hat #chat erstellt");
        assert!(api.asked(&format!("GET /api/servers/{HOME}/audit")));
        click_role(&mut harness, A11y::Button, "Mehr laden");
        wait_for_label(&mut harness, "Ada hat #alt erstellt");
        assert!(api.asked(&format!("GET /api/servers/{HOME}/audit?before=73")));
        assert!(harness.query_by_label("Ada hat #chat erstellt").is_some());
        assert!(
            harness.query_by_label("Mehr laden").is_none(),
            "the last page"
        );
        click(&mut harness, "Art");
        click_role(&mut harness, A11y::ListBoxOption, "Kanäle");
        wait_for(&mut harness, "the filtered page", |h| {
            h.query_by_label("Ada hat #gefiltert erstellt").is_some()
                && h.query_by_label("Ada hat #chat erstellt").is_none()
        });
        assert!(api.asked(&format!("GET /api/servers/{HOME}/audit?kind=channel")));
        // Reactions moderators took off (GEL-149).
        click(&mut harness, "Art");
        click_role(&mut harness, A11y::ListBoxOption, "Nachrichten");
        wait_for_label(&mut harness, "Ada hat #nachrichten erstellt");
        assert!(api.asked(&format!("GET /api/servers/{HOME}/audit?kind=message")));
    }

    /// The same done several times in a row is one row: with every name, or
    /// with every change of an edit. Another day, person or thing is not the
    /// same, and a reason is always said.
    #[test]
    fn what_repeats_is_one_row() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let assign = |n: u128, name: &str| {
            entry(json!({
                "action": "role.assign",
                "user": {"id": Uuid::from_u128(n), "name": name, "avatar_url": null},
                "target": {"id": Uuid::from_u128(9), "name": "Mods"}
            }))
        };
        let settings = |changes: serde_json::Value| {
            entry(json!({"action": "server.update", "changes": changes}))
        };
        let mut banned = [assign(2, "Tom"), assign(3, "Mira")];
        for entry in &mut banned {
            entry.reason = Some("Spam".into());
        }
        let [tom, mira] = banned;
        let entries = [
            assign(2, "Tom"),
            assign(3, "Mira"),
            assign(4, "Jonas"),
            assign(2, "Tom"),
            settings(json!({"afk_timeout_s": {"old": 900, "new": 1800}})),
            settings(json!({"adult": {"old": false, "new": true}})),
            tom,
            mira,
        ];
        let rows = grouped(&entries, &[]);
        let said: Vec<&str> = rows.iter().map(|r| r.said.sentence.as_str()).collect();
        assert_eq!(
            said,
            [
                "Ada hat Tom, Mira und Jonas die Rolle „Mods“ gegeben",
                "Ada hat die Servereinstellungen geändert",
                "Ada hat Tom die Rolle „Mods“ gegeben",
                "Ada hat Mira die Rolle „Mods“ gegeben",
            ]
        );
        assert_eq!(rows[1].said.changes.len(), 2);
    }

    /// Every action the server writes (GEL-140's contract) has its own
    /// sentence.
    #[test]
    fn every_action_has_a_sentence() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for action in [
            "member.kick",
            "member.ban",
            "member.unban",
            "member.prune",
            "member.timeout",
            "member.timeout_lift",
            "member.nickname_reset",
            "server.joins_pause",
            "server.joins_resume",
            "server.rules_ask_again",
            "member.voice_disconnect",
            "member.voice_move",
            "member.voice_mute",
            "member.voice_unmute",
            "member.voice_deafen",
            "member.voice_undeafen",
            "role.create",
            "role.update",
            "role.delete",
            "role.reorder",
            "role.assign",
            "role.unassign",
            "category.create",
            "category.update",
            "category.sync",
            "category.move",
            "category.delete",
            "channel.create",
            "channel.update",
            "channel.move",
            "channel.delete",
            "channel.post_delete",
            "invite.create",
            "invite.revoke",
            "server.update",
            "server.icon",
            "server.icon_remove",
            "server.banner",
            "server.banner_remove",
            "server.transfer",
            "server.template_create",
            "server.template_sync",
            "server.template_delete",
            "server.listing",
            "server.safety",
            "server.whiteboard_clear",
            "message.reaction_remove",
            "message.reaction_clear",
            "server.emoji_add",
            "server.emoji_rename",
            "server.emoji_delete",
            "server.bot_create",
            "server.bot_update",
            "server.bot_token",
            "server.bot_delete",
            "server.webhook_create",
            "server.webhook_update",
            "server.webhook_token",
            "server.webhook_delete",
        ] {
            let e = entry(json!({"action": action}));
            assert_ne!(
                describe(&e, None, &[]).sentence,
                "Ada hat etwas geändert",
                "{action}"
            );
        }
    }
}
