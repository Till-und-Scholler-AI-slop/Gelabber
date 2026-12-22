//! Server settings "Verzeichnis" (web pages/ServerDirectory.tsx,
//! serverDirectory.css, #520): the owner's listing form with its preview
//! as Entdecken shows the row, then the join requests, which the owner and
//! `moderate_members` answer. The pending count follows `jq`
//! (`State::join_requests`).

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    ApiError, DirectoryLanguage, JoinMode, JoinRequest, Listing, ListingSettings,
    ListingSettingsBody, ServerDetail,
};
use gelabber_i18n::{common, members as moderation, server_settings as texts};
use uuid::Uuid;

use super::Load;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, failure_message};
use crate::screens::auth::form_error;
use crate::screens::measure;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::shell::overlays::confirm::Moderation;
use crate::screens::shell::status_editor;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, mix, space};
use crate::widgets::field::layout_unit;
use crate::widgets::{Avatar, Button, InlineStatus, Switch, TextField, snap};

/// `DESCRIPTION_MAX` of web/src/discover/rules.ts.
pub(super) const DESCRIPTION_MAX: usize = 300;
/// `TAG_MIN` and `TAG_MAX`.
const TAG_CHARS: std::ops::RangeInclusive<usize> = 2..=4;
/// `.settings-form`: max-width 560.
const FORM_WIDTH: f32 = 560.0;
/// The form's fields in focus order, for a refused save.
const FIELDS: [&str; 6] = [
    "listed",
    "description",
    "language",
    "join_mode",
    "tag",
    "tag_emoji",
];

/// An answer to a request on its way.
type Answer = Pending<Result<(), ApiError>>;

/// What a moderator does with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Accept,
    Decline,
    /// Bans the account, which also deletes its request (GEL-121).
    Ban,
}

/// The listing form's draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Form {
    pub listed: bool,
    pub description: String,
    /// Empty until a language is picked.
    pub language: String,
    pub join_mode: JoinMode,
    /// The server tag (GEL-98), empty for none.
    pub tag: String,
    pub tag_emoji: String,
}

impl Form {
    /// `formOf`.
    pub fn of(settings: &ListingSettings) -> Self {
        Self {
            listed: settings.listed,
            description: settings.description.clone(),
            language: settings.language.clone().unwrap_or_default(),
            join_mode: settings.join_mode,
            tag: settings.tag.clone().flatten().unwrap_or_default(),
            tag_emoji: settings.tag_emoji.clone().unwrap_or_default(),
        }
    }

    /// Whether it says something else than what the server holds; the
    /// description and the tag count trimmed, the tag only while `listed`.
    pub fn differs(&self, saved: &Self) -> bool {
        self.listed != saved.listed
            || self.description.trim() != saved.description
            || self.language != saved.language
            || self.join_mode != saved.join_mode
            || (self.listed && (self.tag.trim() != saved.tag || self.tag_emoji != saved.tag_emoji))
    }
}

/// `validateDescription`: required once listed, one line of at most
/// [`DESCRIPTION_MAX`] characters.
pub(super) fn validate_description(raw: &str, listed: bool) -> Option<&'static str> {
    let value = raw.trim();
    if listed && value.is_empty() {
        return Some("required");
    }
    if value.chars().count() > DESCRIPTION_MAX {
        return Some("too_long");
    }
    if value.chars().any(char::is_control) {
        return Some("invalid");
    }
    None
}

/// `validateTag`: 2 to 4 letters or digits, or empty for none; an emoji
/// alone is no tag.
pub(super) fn validate_tag(raw: &str, emoji: &str) -> Option<&'static str> {
    let tag = raw.trim();
    if tag.is_empty() {
        return (!emoji.is_empty()).then_some("required");
    }
    let fits = TAG_CHARS.contains(&tag.chars().count()) && tag.chars().all(char::is_alphanumeric);
    (!fits).then_some("invalid")
}

/// `validateLanguage`: one of the languages `GET /api/directory` names.
pub(super) fn validate_language(
    code: &str,
    languages: &[DirectoryLanguage],
) -> Option<&'static str> {
    if code.is_empty() {
        Some("required")
    } else if languages.iter().any(|l| l.code == code) {
        None
    } else {
        Some("invalid")
    }
}

/// `oneLine`: pasted line breaks become spaces.
fn one_line(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut breaking = false;
    for ch in value.chars() {
        if ch == '\r' || ch == '\n' {
            if !breaking {
                out.push(' ');
            }
            breaking = true;
        } else {
            out.push(ch);
            breaking = false;
        }
    }
    out
}

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Directory {
    settings: Option<Result<ListingSettings, ApiError>>,
    settings_load: Load<ListingSettings>,
    /// The draft; `None` follows what the server holds.
    form: Option<Form>,
    errors: FormErrors,
    save: Load<ListingSettings>,
    status: Status,
    requests: Option<Result<Vec<JoinRequest>, ApiError>>,
    requests_load: Load<Vec<JoinRequest>>,
    /// The `jq` changes last seen for this server.
    seen: Option<u64>,
    /// The pending requests: from the queue just read, or the last `jq`.
    count: Option<i64>,
    /// An answer in flight: whose request, and which.
    answer: Option<(Uuid, Reply, Answer)>,
    /// Whose request the ban question is about.
    banning: Option<Uuid>,
    queue_status: Status,
    /// When the section opened: "vor 2 Stunden" needs no live clock.
    opened_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Directory {
    /// Whether the listing form holds something unsaved.
    pub(super) fn unsaved(&self) -> bool {
        match (&self.form, &self.settings) {
            (Some(form), Some(Ok(settings))) => form.differs(&Form::of(settings)),
            _ => false,
        }
    }

    /// The open requests for the anchor's badge, when there are any.
    pub(super) fn pending(&self) -> Option<u64> {
        self.count.filter(|n| *n > 0).map(|n| n as u64)
    }
}

fn reload_settings(app: &AppCtx, d: &mut Directory, server: Uuid) {
    let http = app.client.http().clone();
    d.settings_load = Some(Pending::spawn(app.client, async move {
        http.listing_settings(server).await
    }));
}

fn reload_requests(app: &AppCtx, d: &mut Directory, server: Uuid) {
    let http = app.client.http().clone();
    d.requests_load = Some(Pending::spawn(app.client, async move {
        http.join_requests(server).await
    }));
}

/// Loads what the section shows and takes the answers; `shown` while the
/// caller sees the section, `owner` for the listing form. True once a ban
/// went through, for the ban list.
pub(super) fn poll_loads(
    ui: &Ui,
    app: &mut AppCtx,
    d: &mut Directory,
    detail: &ServerDetail,
    shown: bool,
    owner: bool,
) -> bool {
    let server = detail.server.id;
    if !shown {
        return false;
    }
    if d.opened_at.is_none() {
        d.opened_at = Some(chrono::Utc::now());
    }
    if owner && d.settings.is_none() && d.settings_load.is_none() {
        reload_settings(app, d, server);
    }
    if d.requests.is_none() && d.requests_load.is_none() {
        reload_requests(app, d, server);
    }
    // `jq`: the count changed, so the queue reads itself again.
    let frame = app
        .client
        .with_state(|s| s.join_requests.get(&server).copied());
    if let Some(frame) = frame
        && d.seen != Some(frame.changes)
    {
        let first = d.seen.is_none();
        d.seen = Some(frame.changes);
        d.count = Some(frame.pending);
        if !first || d.requests.is_some() {
            reload_requests(app, d, server);
        }
    }
    if let Some(result) = poll(&mut d.settings_load) {
        d.settings = Some(result);
    }
    if let Some(result) = poll(&mut d.requests_load) {
        // The queue just read is the newest count, too.
        if let Ok(list) = &result {
            d.count = Some(list.len() as i64);
        }
        d.requests = Some(result);
    }
    if let Some(result) = poll(&mut d.save) {
        match result {
            Ok(settings) => {
                d.settings = Some(Ok(settings));
                d.form = None;
                d.status.success(ui, common::saved());
                crate::screens::discover::listing_saved(ui.ctx());
            }
            Err(e) => d.errors.from_failure(&Failure::from_api(&e), &FIELDS),
        }
    }
    // The ban question of a request: the same as a member's ban.
    if let Some(user) = d.banning
        && let Some((yes, moderation)) =
            controls::answer_moderation(ui.ctx(), &format!("request-ban:{user}"))
    {
        d.banning = None;
        if yes {
            d.queue_status.clear();
            let http = app.client.http().clone();
            let pending = Pending::spawn(app.client, async move {
                let delete = moderation.delete.unwrap_or_default();
                http.ban(server, user, Some(&moderation.reason), delete)
                    .await
            });
            d.answer = Some((user, Reply::Ban, pending));
        }
    }
    let mut banned = false;
    let answered = d
        .answer
        .as_mut()
        .and_then(|(user, reply, pending)| pending.take().map(|result| (*user, *reply, result)));
    if let Some((user, reply, result)) = answered {
        d.answer = None;
        match result {
            Ok(()) => {
                // Off the list before the buttons come back.
                if let Some(Ok(list)) = &mut d.requests {
                    list.retain(|r| r.user_id != user);
                    d.count = Some(list.len() as i64);
                }
                match reply {
                    Reply::Accept => app.client.refresh_server(server),
                    Reply::Ban => banned = true,
                    Reply::Decline => {}
                }
            }
            Err(e) => d.queue_status.error(
                ui,
                failure_message(&Failure::from_api(&e), chrono::Utc::now()),
            ),
        }
        reload_requests(app, d, server);
    }
    if d.settings_load.is_some()
        || d.requests_load.is_some()
        || d.save.is_some()
        || d.answer.is_some()
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    banned
}

/// The section's body under its heading: the owner's form, then the queue.
pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    d: &mut Directory,
    detail: &ServerDetail,
    languages: &[DirectoryLanguage],
    owner: bool,
) {
    if owner {
        let width = ui.available_width().min(FORM_WIDTH);
        controls::column(ui, width, |ui| listing(ui, app, d, detail, languages));
        // `.server-directory-requests`: margin-top 12 inside the section's
        // 14px gap.
        ui.add_space(14.0 + 12.0);
    }
    queue(ui, app, d, detail);
}

/// `ListingSettingsPanel`.
fn listing(
    ui: &mut Ui,
    app: &mut AppCtx,
    d: &mut Directory,
    detail: &ServerDetail,
    languages: &[DirectoryLanguage],
) {
    let server = detail.server.id;
    let settings = match &d.settings {
        Some(Ok(settings)) => settings.clone(),
        Some(Err(_)) => {
            let pending = d.settings_load.is_some();
            if crate::widgets::load_error(ui, texts::directory_load_failed(), pending) && !pending {
                reload_settings(app, d, server);
            }
            return;
        }
        None => {
            controls::hint(ui, texts::directory_loading());
            return;
        }
    };
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let saved = Form::of(&settings);
    let mut form = d.form.clone().unwrap_or_else(|| saved.clone());
    let saving = d.save.is_some();
    let mut edited = false;

    if settings.delisted {
        // `.server-directory-delisted`: padding 10 12, the warning tint;
        // under the note why and until when (GEL-176).
        let top = ui.cursor().min;
        let background = ui.painter().add(egui::Shape::Noop);
        let inner = Rect::from_min_size(top + vec2(13.0, 11.0), vec2(width - 26.0, f32::INFINITY));
        let mut note = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        note.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let block = Block::wrapped(
            &note,
            texts::directory_delisted(),
            text::BODY,
            c.text,
            width - 26.0,
        );
        let (rect, response) = note.allocate_exact_size(
            vec2(width - 26.0, layout_unit(block.height())),
            Sense::hover(),
        );
        block.paint(note.painter(), rect.min);
        crate::widgets::announce(&response, egui::Role::Label, texts::directory_delisted());
        if let Some(delisting) = &settings.delisting {
            // The form is the owner's, who got the mail to reply to.
            measure::show(&mut note, app, delisting, true, c.text);
        }
        let rect = Rect::from_min_max(top, pos2(top.x + width, note.min_rect().bottom() + 11.0));
        ui.painter().set(
            background,
            egui::epaint::RectShape::new(
                snap(ui.ctx(), rect),
                corner(theme.radius.md),
                mix(c.bg, c.warning, 0.10),
                Stroke::new(1.0, mix(c.bg, c.warning, 0.40)),
                StrokeKind::Inside,
            ),
        );
        ui.advance_cursor_after_rect(rect);
        ui.add_space(space::S5);
    }

    if listed_switch(ui, &mut form.listed) {
        edited = true;
        d.errors.clear_field("listed");
        d.errors.clear_field("description");
    }
    ui.add_space(space::S5);

    // Beschreibung: label, the 88px field, the count, the error.
    label(ui, texts::directory_description());
    let length = form.description.trim().chars().count();
    let description_error = d.errors.field("description").map(str::to_owned);
    let invalid = description_error.is_some() || length > DESCRIPTION_MAX;
    let field = controls::textarea(
        ui,
        "directory-description",
        texts::directory_description(),
        &mut form.description,
        88.0,
        invalid,
    );
    if field.changed() {
        form.description = one_line(&form.description);
        edited = true;
        d.errors.clear_field("description");
    }
    let count = texts::directory_description_count(length, DESCRIPTION_MAX);
    ui.ctx().accesskit_node_builder(field.id, |node| {
        node.set_description(match &description_error {
            Some(error) => format!("{error} {count}"),
            None => count.clone(),
        });
    });
    ui.add_space(space::S1_5);
    let over = length > DESCRIPTION_MAX;
    controls::paragraph(
        ui,
        &count,
        text::META,
        if over { c.danger } else { c.muted },
        width,
    );
    if let Some(error) = &description_error {
        ui.add_space(space::S1_5);
        controls::paragraph(ui, error, text::META, c.danger, width);
    }
    ui.add_space(space::S5);

    // Sprache: the languages the directory names, "Sprache wählen" until
    // one is picked.
    label(ui, texts::directory_language());
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::directory_language_pick().to_owned()))
            .chain(languages.iter().map(|l| (l.code.clone(), l.name.clone())))
            .collect();
    let select_id = ui.next_auto_id();
    if controls::select(ui, "directory-language", &options, &mut form.language) {
        edited = true;
        d.errors.clear_field("language");
    }
    let language_error = d.errors.field("language").map(str::to_owned);
    ui.ctx().accesskit_node_builder(select_id, |node| {
        node.set_label(texts::directory_language());
        if let Some(error) = &language_error {
            node.set_description(error.clone());
        }
    });
    if let Some(error) = &language_error {
        ui.add_space(space::S1_5);
        controls::paragraph(ui, error, text::META, c.danger, width);
    }
    ui.add_space(space::S5);

    // Beitritt: the two modes as radio cards.
    label(ui, texts::directory_join_mode());
    ui.add_space(2.0);
    let modes = [
        (
            JoinMode::Open,
            texts::directory_join_open(),
            texts::directory_join_open_hint(),
        ),
        (
            JoinMode::Request,
            texts::directory_join_request(),
            texts::directory_join_request_hint(),
        ),
    ];
    for (i, (mode, title, hint)) in modes.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(space::S2);
        }
        // The notification dialog's card: the same look, with its radio role.
        let checked = form.join_mode == mode;
        if crate::screens::shell::overlays::notify::radio_card(
            ui,
            title,
            Some(hint),
            checked,
            false,
        ) {
            form.join_mode = mode;
            edited = true;
            d.errors.clear_field("join_mode");
        }
    }
    ui.add_space(space::S5);

    // Only a listed server has a tag (GEL-98), and a v0.28 server has none
    // to set (remove in v0.30).
    let offers_tag = form.listed && settings.tag.is_some();
    if offers_tag {
        edited |= tag_field(ui, app, d, &mut form);
        ui.add_space(space::S5);
    }

    // Vorschau: the row as Entdecken shows it; its buttons do nothing here.
    // The label, then the list 8 + 18px (`.discover-list` margin) under it.
    let line = layout_unit(text::UI.line_px());
    controls::paint(
        ui,
        ui.cursor().min,
        texts::directory_preview(),
        text::UI,
        c.text,
    );
    ui.add_space(line + space::S2 + 18.0);
    let preview = Listing {
        server_id: server,
        name: detail.server.name.clone(),
        icon_url: detail.server.icon_url.clone(),
        description: form.description.trim().to_owned(),
        language: form.language.clone(),
        member_count: detail.members.len() as i64,
        join_mode: form.join_mode,
        member: false,
        request: None,
        retry_at: None,
    };
    let top = ui.cursor().min;
    crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
    ui.add_space(1.0);
    crate::screens::discover::preview(ui, app, &preview, languages);
    ui.add_space(space::S5);

    form_error(ui, &d.errors);
    let dirty = form.differs(&saved);
    let pressed = super::form_actions::show(ui, dirty, saving, &mut d.status);
    if edited {
        d.status.clear();
    }
    if pressed.reset {
        d.errors = FormErrors::default();
        d.form = None;
        return;
    }
    if pressed.save && dirty && !saving {
        let mut fields: Vec<(&str, String)> = Vec::new();
        match validate_description(&form.description, form.listed) {
            Some("required") => fields.push((
                "description",
                texts::directory_description_required().into(),
            )),
            Some("invalid") => {
                fields.push(("description", texts::directory_description_invalid().into()))
            }
            Some(_) => fields.push((
                "description",
                texts::directory_description_too_long().into(),
            )),
            None => {}
        }
        if validate_language(&form.language, languages).is_some() {
            fields.push(("language", texts::directory_language_required().into()));
        }
        match offers_tag.then(|| validate_tag(&form.tag, &form.tag_emoji)) {
            Some(Some("required")) => {
                fields.push(("tag", texts::directory_tag_required().into()));
            }
            Some(Some(_)) => fields.push(("tag", texts::directory_tag_invalid().into())),
            _ => {}
        }
        if fields.is_empty() {
            d.status.clear();
            let body = ListingSettingsBody {
                listed: form.listed,
                description: form.description.trim().to_owned(),
                language: form.language.clone(),
                join_mode: form.join_mode,
                tag: offers_tag.then(|| form.tag.trim().to_owned()),
                tag_emoji: offers_tag.then(|| form.tag_emoji.clone()),
            };
            let http = app.client.http().clone();
            d.save = Some(Pending::spawn(app.client, async move {
                http.put_listing_settings(server, &body).await
            }));
        } else {
            d.errors.set_fields(fields);
        }
    }
    // The fields keep the focus they have.
    d.errors.focus = None;
    d.form = (form != saved).then_some(form);
}

/// "Server-Tag": the emoji button, the text field, the hint and the error.
/// True when it was edited.
fn tag_field(ui: &mut Ui, app: &AppCtx, d: &mut Directory, form: &mut Form) -> bool {
    const FIELD: &str = "directory-tag";
    label(ui, texts::directory_tag());
    let row = ui.cursor().min;
    let error = ["tag", "tag_emoji"]
        .iter()
        .find_map(|field| d.errors.field(field))
        .map(str::to_owned);
    let left = row.x + 37.0 + 8.0;
    let field_rect = Rect::from_min_max(pos2(left, row.y), pos2(left + 160.0, f32::INFINITY));
    let mut field_ui = ui.new_child(UiBuilder::new().max_rect(field_rect));
    let field = TextField::new(FIELD, &mut form.tag)
        .name(texts::directory_tag())
        .invalid(error.is_some())
        .show(&mut field_ui);
    let mut edited = field.response.changed();
    let button = Rect::from_min_size(row, vec2(37.0, 37.0));
    if let Some(me) = app.client.with_state(|s| s.me().map(|me| me.id)) {
        let title = texts::directory_tag_emoji();
        let emoji = &mut form.tag_emoji;
        edited |= status_editor::emoji_field(ui, FIELD, title, button, me, app.images, emoji);
    }
    ui.advance_cursor_after_rect(button);
    let hint = texts::directory_tag_hint();
    ui.ctx().accesskit_node_builder(field.response.id, |node| {
        node.set_description(match &error {
            Some(error) => format!("{error} {hint}"),
            None => hint.to_owned(),
        });
    });
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    ui.add_space(space::S1_5);
    controls::paragraph(ui, hint, text::META, c.muted, width);
    if let Some(error) = &error {
        ui.add_space(space::S1_5);
        controls::paragraph(ui, error, text::META, c.danger, width);
    }
    if edited {
        d.errors.clear_field("tag");
        d.errors.clear_field("tag_emoji");
    }
    edited
}

/// `.ui-label` over a field, and the field's 6px gap under it.
fn label(ui: &mut Ui, s: &str) {
    let theme = Theme::of(ui.ctx());
    controls::paint(ui, ui.cursor().min, s, text::UI, theme.c.text);
    ui.add_space(layout_unit(text::UI.line_px()) + space::S1_5);
}

/// `Switch` with its label (`.ui-choice-row--between`): 36px (the 4px
/// padding inside the min-height), the label left, the switch right; the
/// whole row toggles it.
fn listed_switch(ui: &mut Ui, on: &mut bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let label = texts::directory_listed();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, label));
    let block = Block::single(ui, label, text::UI, theme.c.text);
    block.paint(
        ui.painter(),
        pos2(rect.left(), rect.center().y - block.height() / 2.0),
    );
    let at = Rect::from_min_size(
        pos2(rect.right() - 38.0, rect.center().y - 11.0),
        vec2(38.0, 22.0),
    );
    let mut value = *on;
    let mut changed = controls::place(
        ui,
        UiBuilder::new().max_rect(at).id_salt("directory-listed"),
        |ui| ui.add(Switch::new(&mut value)).changed(),
    );
    if response.clicked() && !changed {
        value = !value;
        changed = true;
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    *on = value;
    changed
}

/// `JoinRequestQueue`: "Beitrittsanfragen" with its status line, then the
/// rows with Annehmen and Ablehnen.
fn queue(ui: &mut Ui, app: &mut AppCtx, d: &mut Directory, detail: &ServerDetail) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let server = detail.server.id;
    let width = ui.available_width();
    controls::row(ui, 12.0, layout_unit(text::UI.line_px()), |ui| {
        let title = texts::join_requests_title();
        let block = Block::single(ui, title, text::UI.weight(600.0), c.text);
        let (rect, response) = ui.allocate_exact_size(block.size(), Sense::hover());
        block.paint(ui.painter(), rect.min);
        crate::widgets::announce(&response, egui::Role::Heading, title);
        if let Some((m, t)) = d.queue_status.current(ui) {
            ui.add(InlineStatus::new(Some(&m), t));
        }
    });
    ui.add_space(10.0);
    let list = match &d.requests {
        None => {
            controls::hint(ui, texts::join_requests_loading());
            return;
        }
        Some(Err(_)) => {
            let pending = d.requests_load.is_some();
            if crate::widgets::load_error(ui, texts::join_requests_load_failed(), pending)
                && !pending
            {
                reload_requests(app, d, server);
            }
            return;
        }
        Some(Ok(list)) if list.is_empty() => {
            controls::hint(ui, texts::join_requests_empty());
            return;
        }
        Some(Ok(list)) => list.clone(),
    };
    let now = d.opened_at.unwrap_or_else(chrono::Utc::now);
    let top = ui.cursor().min;
    crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
    ui.add_space(1.0);
    let busy = d.answer.as_ref().map(|(user, reply, _)| (*user, *reply));
    for request in &list {
        let user = request.user_id;
        match request_row(ui, app, request, now, busy, width) {
            Some(Reply::Ban) => {
                d.banning = Some(user);
                controls::ask(
                    ui.ctx(),
                    Confirm::moderation(
                        &format!("request-ban:{user}"),
                        moderation::moderation_ban_title(&request.name),
                        Some(moderation::moderation_ban_message()),
                        moderation::moderation_ban(),
                        Moderation::ban(),
                    ),
                );
            }
            Some(reply) => {
                d.queue_status.clear();
                let http = app.client.http().clone();
                let pending = Pending::spawn(app.client, async move {
                    if reply == Reply::Accept {
                        http.accept_join_request(server, user).await
                    } else {
                        http.decline_join_request(server, user).await
                    }
                });
                d.answer = Some((user, reply, pending));
            }
            None => {}
        }
    }
}

/// One request: avatar, "Kai · vor 2 Stunden" and the message, then
/// Annehmen, Ablehnen and Sperren (GEL-121). The one pressed.
fn request_row(
    ui: &mut Ui,
    app: &AppCtx,
    request: &JoinRequest,
    now: chrono::DateTime<chrono::Utc>,
    busy: Option<(Uuid, Reply)>,
    width: f32,
) -> Option<Reply> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let accept_label = texts::join_requests_accept();
    let decline_label = texts::join_requests_decline();
    let ban_label = moderation::moderation_ban();
    let pending = |reply: Reply| busy == Some((request.user_id, reply));
    let accept = Button::new(accept_label)
        .small()
        .primary()
        .disabled(busy.is_some())
        .pending(pending(Reply::Accept).then_some(accept_label));
    let decline = Button::new(decline_label)
        .small()
        .disabled(busy.is_some())
        .pending(pending(Reply::Decline).then_some(decline_label));
    let ban = Button::new(ban_label)
        .small()
        .variant(crate::widgets::ButtonVariant::DangerOutline)
        .disabled(busy.is_some())
        .pending(pending(Reply::Ban).then_some(ban_label));
    let actions_w =
        accept.natural_width(ui) + 8.0 + decline.natural_width(ui) + 8.0 + ban.natural_width(ui);
    let text_w = (width - 32.0 - 12.0 - 12.0 - actions_w).max(40.0);
    // A request that came in since the section opened is clamped to it.
    let at = request.created_at.min(now);
    let when = crate::screens::chat::time::format_from_now(at, now);
    let name = Block::single(ui, &request.name, text::UI, c.text);
    let when = Block::single(ui, &format!(" · {when}"), text::UI.weight(400.0), c.muted);
    let message = (!request.message.is_empty())
        .then(|| Block::wrapped(ui, &request.message, text::BODY, c.muted, text_w));
    let name_h = layout_unit(name.height());
    let text_h = name_h + message.as_ref().map_or(0.0, |m| 2.0 + m.height());
    let inner = text_h.max(32.0);
    let height = (8.0 + inner + 8.0).max(56.0) + 1.0;
    let left = ui.cursor().min.x;
    let top = ui.cursor().min.y;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    let mid = top + (height - 1.0) / 2.0;
    let painter = ui.painter().clone();
    crate::widgets::rule_h(&painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    Avatar::new(Some(request.user_id), &request.name)
        .image(request.avatar_url.as_deref(), app.images)
        .paint(
            ui,
            Rect::from_min_size(pos2(left, mid - 16.0), vec2(32.0, 32.0)),
        );
    let x = left + 32.0 + 12.0;
    let mut y = mid - text_h / 2.0;
    let clip = Rect::from_min_size(pos2(x, top), vec2(text_w, height));
    name.paint(&painter.with_clip_rect(clip), pos2(x, y));
    when.paint(&painter.with_clip_rect(clip), pos2(x + name.width(), y));
    y += name_h + 2.0;
    if let Some(message) = &message {
        message.paint(&painter, pos2(x, y));
    }
    let mut x = left + width - actions_w;
    let mut place = |button: Button<'_>| {
        let w = button.natural_width(ui);
        let at = Rect::from_min_size(pos2(x, mid - 16.0), vec2(w, 32.0));
        x += w + 8.0;
        let response = ui.put(at, button.width(w));
        // `aria-describedby` the person's name.
        let name = request.name.clone();
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(name));
        response.clicked()
    };
    let pressed = [
        (place(accept), Reply::Accept),
        (place(decline), Reply::Decline),
        (place(ban), Reply::Ban),
    ];
    ui.allocate_rect(rect, Sense::hover());
    pressed
        .into_iter()
        .find_map(|(clicked, reply)| clicked.then_some(reply))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::{click_last, click_role, wait_until_idle};

    fn languages() -> Vec<DirectoryLanguage> {
        serde_json::from_value(serde_json::json!([
            {"code": "de", "name": "Deutsch", "listings": 1},
            {"code": "en", "name": "English", "listings": 0}
        ]))
        .unwrap()
    }

    /// The cases of discover/rules.test.ts.
    #[test]
    fn the_listing_rules() {
        assert_eq!(validate_description("  ", true), Some("required"));
        assert_eq!(validate_description("", false), None);
        assert_eq!(validate_description(&"a".repeat(300), true), None);
        assert_eq!(
            validate_description(&"a".repeat(301), false),
            Some("too_long")
        );
        assert_eq!(validate_description("a\u{7}b", true), Some("invalid"));
        assert_eq!(validate_language("", &languages()), Some("required"));
        assert_eq!(validate_language("en", &languages()), None);
        assert_eq!(validate_language("xx", &languages()), Some("invalid"));
        assert_eq!(one_line("a\r\n\nb\nc"), "a b c");
        for (tag, emoji, code) in [
            ("", "", None),
            (" ", "🎬", Some("required")),
            ("FILM", "", None),
            (" ab ", "🎬", None),
            ("ÄÖ9", "", None),
            ("F", "", Some("invalid")),
            ("FILMS", "", Some("invalid")),
            ("F M", "", Some("invalid")),
            ("F🎬", "", Some("invalid")),
        ] {
            assert_eq!(validate_tag(tag, emoji), code, "{tag:?} {emoji:?}");
        }
    }

    #[test]
    fn a_draft_differs_from_what_is_saved() {
        let saved = Form {
            listed: true,
            description: "Gemütlich.".into(),
            language: "de".into(),
            join_mode: JoinMode::Request,
            tag: "FILM".into(),
            tag_emoji: String::new(),
        };
        let mut draft = saved.clone();
        draft.description = "  Gemütlich. ".into();
        assert!(!draft.differs(&saved));
        draft.join_mode = JoinMode::Open;
        assert!(draft.differs(&saved));
        draft.join_mode = saved.join_mode;
        draft.tag = " FILM ".into();
        assert!(!draft.differs(&saved));
        draft.tag_emoji = "🎬".into();
        assert!(draft.differs(&saved));
    }

    // ------------------------------------------------- drawn, kittest

    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, workspace};
    use crate::platform::paths::testing::TempConfig;

    type Harness = egui_kittest::Harness<'static, crate::Launcher>;
    /// Writes with their bodies.
    type Sent = Arc<Mutex<Vec<(String, String)>>>;

    const KAI: &str = "00000000-0000-4000-8000-000000000044";

    struct Stand {
        /// Lena's role on Wohnzimmer and her permissions there.
        role: &'static str,
        permissions: Value,
        /// What `GET /directory` answers: on, off, or (`None`) a failure.
        directory: Option<bool>,
        settings: Value,
    }

    fn settings(listed: bool, description: &str, language: Value, delisted: bool) -> Value {
        json!({
            "listed": listed, "description": description, "language": language,
            "join_mode": "request", "delisted": delisted, "listed_at": null
        })
    }

    fn owner(settings: Value) -> Stand {
        Stand {
            role: "owner",
            permissions: json!(["manage_server", "moderate_members", "manage_channels"]),
            directory: Some(true),
            settings,
        }
    }

    /// Wohnzimmer as `stand` says, with Kai's request in the queue until it
    /// is answered.
    fn api(stand: Stand, sent: Sent) -> FakeApi {
        let answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        FakeApi::start(true, move |method, path, body| {
            use std::sync::atomic::Ordering;
            let base = format!("/servers/{HOME}");
            let write = || {
                sent.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
            };
            match (method, path) {
                ("GET", "/directory") if stand.directory == Some(true) => {
                    Some(Reply::json(json!({
                        "enabled": true,
                        "languages": [
                            {"code": "de", "name": "Deutsch", "listings": 1},
                            {"code": "en", "name": "English", "listings": 0}
                        ]
                    })))
                }
                ("GET", "/directory") if stand.directory == Some(false) => {
                    Some(Reply::json(json!({"enabled": false, "languages": []})))
                }
                ("GET", "/directory") => Some(Reply::error(500, "internal")),
                ("GET", "/servers") => {
                    let mut list = workspace(method, path)?.body;
                    list[0]["role"] = json!(stand.role);
                    list[0]["permissions"] = stand.permissions.clone();
                    Some(Reply::json(list))
                }
                ("GET", p) if p == base => {
                    let mut server = workspace(method, path)?.body;
                    server["role"] = json!(stand.role);
                    server["permissions"] = stand.permissions.clone();
                    Some(Reply::json(server))
                }
                ("GET", p) if p == format!("{base}/listing") => {
                    Some(Reply::json(stand.settings.clone()))
                }
                ("PUT", p) if p == format!("{base}/listing") => {
                    write();
                    let mut saved: Value = serde_json::from_str(body).ok()?;
                    saved["delisted"] = json!(false);
                    saved["listed_at"] = json!("2026-11-11T10:00:00Z");
                    Some(Reply::json(saved))
                }
                ("GET", p) if p == format!("{base}/join-requests") => {
                    if answered.load(Ordering::SeqCst) {
                        return Some(Reply::json(json!([])));
                    }
                    Some(Reply::json(json!([{
                        "user_id": KAI, "name": "Kai", "avatar_url": null,
                        "message": "Darf ich mitmachen?",
                        "created_at": "2026-11-11T08:00:00Z"
                    }])))
                }
                ("POST", p) if p.starts_with(&format!("{base}/join-requests/")) => {
                    write();
                    answered.store(true, Ordering::SeqCst);
                    Some(Reply::status(204, Value::Null))
                }
                // A ban deletes the account's request too.
                ("POST", p) if p == format!("{base}/ban") => {
                    write();
                    answered.store(true, Ordering::SeqCst);
                    Some(Reply::json(Value::Null))
                }
                _ => workspace(method, path),
            }
        })
    }

    fn route() -> String {
        format!("/s/{HOME}/settings")
    }

    /// To the section, as the scene does: a row out of view takes no click.
    /// The click waits for the page's loads: a jump while they load stops
    /// at the end of the shorter page, and the form that comes in then puts
    /// Speichern under the window's edge (GEL-71).
    fn open_section(harness: &mut Harness) {
        click_role(harness, Role::Link, "Verzeichnis");
        wait_until_idle(harness);
    }

    /// Verzeichnis' Speichern: the last one, after Allgemein's.
    fn save_button<'a>(
        harness: &'a egui_kittest::Harness<'_, crate::Launcher>,
    ) -> egui_kittest::Node<'a> {
        harness
            .query_all_by_role_and_label(Role::Button, "Speichern")
            .last()
            .expect("Speichern")
    }

    /// Clicks Verzeichnis' Speichern.
    fn save(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) {
        click_last(harness, Role::Button, "Speichern");
    }

    fn sent_to(sent: &Sent, line: &str) -> Option<String> {
        sent.lock()
            .iter()
            .find(|(l, _)| l == line)
            .map(|(_, b)| b.clone())
    }

    /// The owner lists the server: the switch, then Speichern sends all
    /// four fields; the preview shows the row others see.
    #[test]
    fn the_owner_lists_the_server() {
        let _config = TempConfig::new("directory-owner");
        let sent = Sent::default();
        let stand = owner(settings(false, "Gemütliche Abende.", json!("de"), false));
        let api = api(stand, Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        // The preview's button is drawn but takes no click, and screen
        // readers skip it (`inert`).
        let preview = harness.get_by_role_and_label(Role::Button, "Beitritt anfragen");
        assert!(preview.accesskit_node().is_disabled());
        assert!(preview.accesskit_node().is_hidden());
        assert!(save_button(&harness).accesskit_node().is_disabled());
        click_role(&mut harness, Role::Switch, "Im Verzeichnis zeigen");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::RadioButton, "Offen");
        wait_until_idle(&mut harness);
        // An open server offers Beitreten in the preview.
        harness.get_by_role_and_label(Role::Button, "Beitreten");
        save(&mut harness);
        let put = format!("PUT /servers/{HOME}/listing");
        wait_for(&mut harness, "the save", |_| api.saw(&put));
        let body: Value = serde_json::from_str(&sent_to(&sent, &put).unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"listed": true, "description": "Gemütliche Abende.",
                   "language": "de", "join_mode": "open"})
        );
        // Saved: the form follows the answer, Speichern waits again.
        wait_for(&mut harness, "the saved form", |h| {
            save_button(h).accesskit_node().is_disabled()
        });
    }

    /// GEL-134: "Zurücksetzen" shows once something is changed and brings
    /// the listing back; until then leaving the settings asks.
    #[test]
    fn the_listing_goes_back_to_what_is_saved() {
        let _config = TempConfig::new("directory-reset");
        let sent = Sent::default();
        let listed = settings(true, "Gemütlich.", json!("de"), false);
        let api = api(owner(listed), Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        let shown = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.get_by_role_and_label(Role::Switch, "Im Verzeichnis zeigen")
                .accesskit_node()
                .toggled()
        };
        let unsaved = |h: &mut egui_kittest::Harness<'_, crate::Launcher>| {
            h.state_mut().app().expect("the app").nav().unsaved()
        };
        let saved = shown(&harness);
        assert!(harness.query_by_label("Zurücksetzen").is_none());
        assert!(!unsaved(&mut harness));
        click_role(&mut harness, Role::Switch, "Im Verzeichnis zeigen");
        crate::app::testkit::wait_for_label(&mut harness, "Zurücksetzen");
        assert_ne!(shown(&harness), saved);
        assert!(unsaved(&mut harness));
        click_role(&mut harness, Role::Button, "Zurücksetzen");
        wait_for(&mut harness, "the saved listing", |h| {
            h.query_by_label("Zurücksetzen").is_none()
        });
        assert_eq!(shown(&harness), saved);
        assert!(!unsaved(&mut harness));
        assert!(!api.saw(&format!("PUT /servers/{HOME}/listing")));
    }

    /// GEL-98: a listed server's owner sets its tag; unlisted there is
    /// none to set, nor on a v0.28 server, which sends no `tag` (remove in
    /// v0.30).
    #[test]
    fn a_listed_server_has_a_tag() {
        let field = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all_by_role_and_label(Role::TextInput, "Server-Tag")
                .next()
                .map(|n| n.accesskit_node().description().unwrap_or_default())
        };
        let _config = TempConfig::new("directory-tag");
        let mut listed = settings(true, "Gemütlich.", json!("de"), false);
        let old = api(owner(listed.clone()), Sent::default());
        let mut harness = launcher(&old, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        harness.get_by_role_and_label(Role::Switch, "Im Verzeichnis zeigen");
        assert_eq!(field(&harness), None);

        listed["tag"] = Value::Null;
        listed["tag_emoji"] = Value::Null;
        let sent = Sent::default();
        let api = api(owner(listed), Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        for shown in [false, true] {
            click_role(&mut harness, Role::Switch, "Im Verzeichnis zeigen");
            wait_until_idle(&mut harness);
            assert_eq!(field(&harness).is_some(), shown);
        }
        let write = |h: &mut Harness, text: &str| {
            let input = |h: &Harness| {
                h.get_by_role_and_label(Role::TextInput, "Server-Tag")
                    .focus()
            };
            input(h);
            h.step();
            h.get_by_role_and_label(Role::TextInput, "Server-Tag")
                .type_text(text);
            wait_until_idle(h);
        };
        let put = format!("PUT /servers/{HOME}/listing");
        write(&mut harness, "F");
        save(&mut harness);
        wait_until_idle(&mut harness);
        assert!(
            field(&harness)
                .unwrap()
                .contains("Bitte 2 bis 4 Buchstaben")
        );
        assert!(!api.saw(&put));
        write(&mut harness, "ILM");
        save(&mut harness);
        wait_for(&mut harness, "the save", |_| api.saw(&put));
        let body: Value = serde_json::from_str(&sent_to(&sent, &put).unwrap()).unwrap();
        assert_eq!(
            (&body["tag"], &body["tag_emoji"]),
            (&json!("FILM"), &json!(""))
        );
        wait_for(&mut harness, "the saved form", |h| {
            save_button(h).accesskit_node().is_disabled()
        });
    }

    /// Listed without a description or a language, nothing is sent.
    #[test]
    fn a_listing_needs_a_description_and_a_language() {
        let _config = TempConfig::new("directory-required");
        let sent = Sent::default();
        let api = api(owner(settings(false, "", Value::Null, true)), sent);
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        // The operator took it out: the note says so, and without a
        // measure no lines follow.
        harness.get_by_label("Der Betreiber hat diesen Server aus dem Verzeichnis genommen.");
        assert!(
            harness
                .query_by_label_contains("Wende dich an den Betreiber")
                .is_none()
        );
        click_role(&mut harness, Role::Switch, "Im Verzeichnis zeigen");
        wait_until_idle(&mut harness);
        save(&mut harness);
        wait_until_idle(&mut harness);
        assert!(!api.saw(&format!("PUT /servers/{HOME}/listing")));
        let described = |label: &str, text: &str| {
            harness.query_all_by_label(label).any(|n| {
                n.accesskit_node()
                    .description()
                    .is_some_and(|d| d.contains(text))
            })
        };
        assert!(described(
            "Beschreibung",
            "Im Verzeichnis braucht der Server eine Beschreibung."
        ));
        assert!(described("Sprache", "Bitte eine Sprache wählen."));
    }

    /// Delisted, `delisting` as the server sends it to whoever may
    /// manage the server.
    fn delisted(delisting: Value) -> Value {
        let mut settings = settings(true, "Gemütlich.", json!("de"), true);
        settings["delisting"] = delisting;
        settings
    }

    const REVIEW: &str =
        "Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.";

    /// The owner reads under the note why, whom to contact and how to ask
    /// for a review (GEL-176).
    #[test]
    fn the_owner_reads_why_the_server_was_delisted() {
        let _config = TempConfig::new("directory-delisting-owner");
        let stand = owner(delisted(json!({"reason": "Werbung für Fremdseiten",
            "until": null, "contact": "mailto:abuse@example.org"})));
        let api = api(stand, Sent::default());
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        harness.get_by_label("Der Betreiber hat diesen Server aus dem Verzeichnis genommen.");
        harness.get_by_label("Grund: Werbung für Fremdseiten");
        harness.get_by_label("Wende dich an den Betreiber: abuse@example.org");
        harness.get_by_label(REVIEW);
        assert!(harness.query_by_label_contains("Bis ").is_none());
        let recording = crate::platform::open_testing::Recording::start();
        click_role(&mut harness, Role::Link, "abuse@example.org");
        assert_eq!(recording.opened(), ["mailto:abuse@example.org"]);
    }

    /// GEL-219: switched off by the operator, Verzeichnis stays in the
    /// anchor row for the owner and only says so; nothing is loaded.
    #[test]
    fn a_switched_off_directory_only_says_so() {
        let _config = TempConfig::new("directory-off");
        let stand = Stand {
            directory: Some(false),
            ..owner(settings(true, "Gemütlich.", json!("de"), false))
        };
        let api = api(stand, Sent::default());
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        wait_for(&mut harness, "the directory status", |_| {
            api.saw("GET /directory")
        });
        open_section(&mut harness);
        harness.get_by_label("Das Verzeichnis ist auf dieser Instanz ausgeschaltet.");
        assert!(harness.query_by_label("Im Verzeichnis zeigen").is_none());
        assert!(!api.saw(&format!("GET /servers/{HOME}/listing")));
        assert!(!api.saw(&format!("GET /servers/{HOME}/join-requests")));
    }

    /// Someone who may moderate members answers the requests but has no
    /// listing form; the anchor counts the open requests.
    #[test]
    fn a_moderator_accepts_a_request() {
        let _config = TempConfig::new("directory-moderator");
        let sent = Sent::default();
        let stand = Stand {
            role: "member",
            permissions: json!(["moderate_members"]),
            directory: Some(true),
            settings: settings(true, "Gemütlich.", json!("de"), false),
        };
        let api = api(stand, Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        open_section(&mut harness);
        let link = harness.get_by_role_and_label(Role::Link, "Verzeichnis");
        assert_eq!(
            link.accesskit_node().description().as_deref(),
            Some("1 offene Anfrage")
        );
        assert!(harness.query_by_label("Im Verzeichnis zeigen").is_none());
        assert!(!api.saw(&format!("GET /servers/{HOME}/listing")));
        click_role(&mut harness, Role::Button, "Annehmen");
        let accept = format!("POST /servers/{HOME}/join-requests/{KAI}/accept");
        wait_for(&mut harness, "the answer", |_| api.saw(&accept));
        wait_for(&mut harness, "the row to go", |h| {
            h.query_by_label("Annehmen").is_none()
        });
        assert!(sent_to(&sent, &accept).is_some());
    }

    /// "Sperren" on a request asks the member ban's question and bans the
    /// account, which leaves the queue; the ban list is read again
    /// (GEL-121).
    #[test]
    fn a_moderator_bans_the_account_of_a_request() {
        let _config = TempConfig::new("directory-ban");
        let sent = Sent::default();
        let stand = Stand {
            role: "member",
            permissions: json!(["moderate_members"]),
            directory: Some(true),
            settings: settings(true, "Gemütlich.", json!("de"), false),
        };
        let api = api(stand, Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        open_section(&mut harness);
        let bans = format!("GET /servers/{HOME}/bans");
        let asked = |api: &FakeApi| api.seen.lock().iter().filter(|r| **r == bans).count();
        wait_for(&mut harness, "the ban list", |_| asked(&api) == 1);
        click_role(&mut harness, Role::Button, "Sperren");
        crate::app::testkit::wait_for_label(&mut harness, "Kai sperren?");
        harness.get_by_label("Nachrichten löschen");
        click_last(&mut harness, Role::Button, "Sperren");
        let ban = format!("POST /servers/{HOME}/ban");
        wait_for(&mut harness, "the ban", |_| api.saw(&ban));
        let body: Value = serde_json::from_str(&sent_to(&sent, &ban).unwrap()).unwrap();
        assert_eq!(body, json!({"user_id": KAI, "delete_messages_seconds": 0}));
        wait_for(&mut harness, "the row to go", |h| {
            h.query_by_label("Annehmen").is_none()
        });
        wait_for(&mut harness, "the ban list again", |_| asked(&api) == 2);
    }

    /// Without the right, or while the status is not known (its check
    /// failed), there is no section; switched off, see
    /// `a_switched_off_directory_only_says_so`.
    #[test]
    fn the_section_is_for_the_owner_and_moderators_once_answered() {
        let _config = TempConfig::new("directory-gated");
        for stand in [
            Stand {
                role: "member",
                permissions: json!([]),
                directory: Some(true),
                settings: settings(false, "", Value::Null, false),
            },
            Stand {
                directory: None,
                ..owner(settings(false, "", Value::Null, false))
            },
        ] {
            let directory = stand.directory;
            let api = api(stand, Sent::default());
            let mut harness = launcher(&api, &route());
            wait_for(&mut harness, "the members", |h| {
                h.query_by_role_and_label(Role::Link, "Mitglieder")
                    .is_some()
            });
            wait_for(&mut harness, "the status", |_| api.saw("GET /directory"));
            wait_until_idle(&mut harness);
            assert!(
                harness
                    .query_by_role_and_label(Role::Link, "Verzeichnis")
                    .is_none(),
                "directory {directory:?}"
            );
            assert!(!api.saw(&format!("GET /servers/{HOME}/join-requests")));
        }
    }
}
