//! Server settings "Verzeichnis" (web pages/ServerDirectory.tsx,
//! serverDirectory.css, #520): the owner's listing form with its preview
//! as Entdecken shows the row, then the join requests (join_requests.rs).

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    ApiError, DirectoryLanguage, JoinMode, Listing, ListingSettings, ListingSettingsBody, Server,
    ServerDetail,
};
use gelabber_i18n::{common, discovery, server_settings as texts};
use uuid::Uuid;

use super::join_requests::JoinRequests;
use super::{Load, description, join_question};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::auth::form_error;
use crate::screens::measure;
use crate::screens::settings::controls::{self, Status};
use crate::screens::shell::status_editor::{self, EmojiButton};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, mix, space};
use crate::widgets::field::layout_unit;
use crate::widgets::{Switch, TextField, snap};

/// `TAG_MIN` and `TAG_MAX`.
const TAG_CHARS: std::ops::RangeInclusive<usize> = 2..=4;
/// `.settings-form`: max-width 560.
const FORM_WIDTH: f32 = 560.0;
/// The form's fields in focus order, for a refused save.
const FIELDS: [&str; 8] = [
    "listed",
    "description",
    "language",
    "topic",
    "join_mode",
    "request_prompt",
    "tag",
    "tag_emoji",
];

/// The listing form's draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Form {
    pub listed: bool,
    pub description: String,
    /// Empty until a language is picked.
    pub language: String,
    /// Empty until a topic is picked (GEL-168).
    pub topic: String,
    pub join_mode: JoinMode,
    /// The server tag (GEL-98), empty for none.
    pub tag: String,
    pub tag_emoji: String,
    /// The question to who asks to join (GEL-150), empty for none.
    pub prompt: String,
    pub message_required: bool,
}

impl Form {
    /// `formOf`. The description is the server's own, which Allgemein edits
    /// too (GEL-130), and so is what a request is asked, which Einladungen
    /// does (GEL-153).
    pub fn of(settings: &ListingSettings, server: &Server) -> Self {
        Self {
            listed: settings.listed,
            description: server.description.clone(),
            language: settings.language.clone().unwrap_or_default(),
            topic: settings.topic.clone().unwrap_or_default(),
            join_mode: settings.join_mode,
            tag: settings.tag.clone().unwrap_or_default(),
            tag_emoji: settings.tag_emoji.clone().unwrap_or_default(),
            prompt: server.join_request_prompt.clone().unwrap_or_default(),
            message_required: server.join_message_required,
        }
    }

    /// Whether it says something else than what the server holds; the
    /// texts count trimmed, the tag only while `listed`, what a request has
    /// to say only while there are requests.
    pub fn differs(&self, saved: &Self) -> bool {
        self.listed != saved.listed
            || self.description.trim() != saved.description
            || self.language != saved.language
            || self.topic != saved.topic
            || self.join_mode != saved.join_mode
            || (self.listed && (self.tag.trim() != saved.tag || self.tag_emoji != saved.tag_emoji))
            || (self.join_mode == JoinMode::Request
                && (self.prompt.trim() != saved.prompt
                    || self.message_required != saved.message_required))
    }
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

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Directory {
    settings: Option<Result<ListingSettings, ApiError>>,
    settings_load: Load<ListingSettings>,
    /// The server's 18+ mark when the settings were read (GEL-264), and
    /// which read of the server it is from.
    read_at: Option<(Option<bool>, u64)>,
    /// The draft; `None` follows what the server holds.
    form: Option<Form>,
    /// The saved description last shown.
    described: String,
    errors: FormErrors,
    save: Load<ListingSettings>,
    status: Status,
    requests: JoinRequests,
}

impl Directory {
    /// Whether the listing form holds something unsaved.
    pub(super) fn unsaved(&self, server: &Server) -> bool {
        match (&self.form, &self.settings) {
            (Some(form), Some(Ok(settings))) => form.differs(&Form::of(settings, server)),
            _ => false,
        }
    }

    /// The open requests for the anchor's badge, when there are any.
    pub(super) fn pending(&self) -> Option<u64> {
        self.requests.pending()
    }
}

fn reload_settings(app: &AppCtx, d: &mut Directory, server: Uuid) {
    let http = app.client.http().clone();
    d.settings_load = Some(Pending::spawn(app.client, async move {
        http.listing_settings(server).await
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
    // The mark takes the server out of the directory (GEL-264); one set and
    // gone again meanwhile leaves only another read of the server behind.
    let read = app.client.with_state(|s| s.detail_read(server));
    let read_at = Some((detail.server.adult, read));
    if owner && d.read_at != read_at {
        d.read_at = read_at;
        reload_settings(app, d, server);
    }
    if let Some(result) = poll(&mut d.settings_load) {
        // A draft that left the switch alone follows.
        if let (Some(form), Some(Ok(before)), Ok(now)) = (&mut d.form, &d.settings, &result)
            && form.listed == before.listed
        {
            form.listed = now.listed;
        }
        d.settings = Some(result);
    }
    if let Some(result) = poll(&mut d.save) {
        match result {
            Ok(settings) => {
                app.client.listing_saved(server, &settings);
                d.settings = Some(Ok(settings));
                d.form = None;
                d.status.success(ui, common::saved());
                crate::screens::discover::listing_saved(ui.ctx());
            }
            Err(e) => description::refused(&mut d.errors, &Failure::from_api(&e), &FIELDS),
        }
    }
    // It stays out when the mark goes: neither what was read before nor an
    // unsaved draft lists it again.
    if detail.server.adult == Some(true) {
        if let Some(Ok(settings)) = &mut d.settings {
            settings.listed = false;
        }
        if let Some(form) = &mut d.form {
            form.listed = false;
        }
    }
    if d.settings_load.is_some() || d.save.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    d.requests.poll(ui, app, server)
}

/// The section's body under its heading: the owner's form, then the queue,
/// whose top it returns.
pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    d: &mut Directory,
    detail: &ServerDetail,
    languages: &[DirectoryLanguage],
    owner: bool,
) -> f32 {
    if owner {
        let width = ui.available_width().min(FORM_WIDTH);
        controls::column(ui, width, |ui| listing(ui, app, d, detail, languages));
        // `.server-directory-requests`: margin-top 12 inside the section's
        // 14px gap.
        ui.add_space(14.0 + 12.0);
    }
    let requests = ui.cursor().min.y;
    d.requests.section(ui, app, detail.server.id);
    requests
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
    let saved = Form::of(&settings, &detail.server);
    // Allgemein saved another one: a draft that left it alone follows.
    if let Some(form) = &mut d.form
        && form.description == d.described
    {
        form.description.clone_from(&saved.description);
    }
    d.described.clone_from(&saved.description);
    // Every way in takes a request (GEL-153): the listing's own choice
    // waits, and what a request is asked is edited with that setting.
    let approval = detail.server.join_approval;
    if approval && let Some(form) = &mut d.form {
        form.prompt.clone_from(&saved.prompt);
        form.message_required = saved.message_required;
    }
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

    let adult = detail.server.adult == Some(true);
    if adult {
        let (id, role) = ("directory-adult", egui::Role::Label);
        let note = texts::directory_adult();
        controls::read_paragraph(ui, id, role, note, text::META, c.muted, width);
        ui.add_space(space::S5);
    }
    let listed = ui
        .add_enabled_ui(!adult, |ui| {
            switch(
                ui,
                "directory-listed",
                texts::directory_listed(),
                &mut form.listed,
            )
        })
        .inner;
    if listed {
        edited = true;
        // Only a listed server needs the last two.
        for field in ["listed", "description", "topic"] {
            d.errors.clear_field(field);
        }
    }
    ui.add_space(space::S5);

    if description::field(
        ui,
        "directory-description",
        &mut form.description,
        Some(texts::directory_description_hint()),
        d.errors.field("description"),
    ) {
        edited = true;
        d.errors.clear_field("description");
    }
    ui.add_space(space::S5);

    // Sprache: the languages the directory names, "Sprache wählen" until
    // one is picked.
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::directory_language_pick().to_owned()))
            .chain(languages.iter().map(|l| (l.code.clone(), l.name.clone())))
            .collect();
    let title = texts::directory_language();
    edited |= select(ui, d, "language", title, &options, &mut form.language);

    // Thema (GEL-168).
    let topics = discovery::TOPICS.into_iter();
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::directory_topic_pick().to_owned()))
            .chain(topics.filter_map(|key| Some((key.into(), discovery::topic(key)?.into()))))
            .collect();
    let title = texts::directory_topic();
    edited |= select(ui, d, "topic", title, &options, &mut form.topic);

    // Beitritt: the two modes as radio cards, or why there is no choice.
    label(ui, texts::directory_join_mode());
    ui.add_space(2.0);
    if approval {
        let note = texts::directory_join_approval();
        let (id, role) = ("directory-join-approval", egui::Role::Label);
        controls::read_paragraph(ui, id, role, note, text::META, c.muted, width);
    }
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
    let modes = modes.into_iter().filter(|_| !approval);
    for (i, (mode, title, hint)) in modes.enumerate() {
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

    // What a request has to say (GEL-150): only where there are requests.
    let offers_prompt = !approval && form.join_mode == JoinMode::Request;
    if offers_prompt {
        let error = d.errors.field("request_prompt");
        let (prompt, required) = (&mut form.prompt, &mut form.message_required);
        let change = join_question::fields(ui, "directory", prompt, required, error);
        if change.prompt {
            d.errors.clear_field("request_prompt");
        }
        edited |= change.prompt || change.required;
        ui.add_space(space::S5);
    }

    // Only a listed server has a tag (GEL-98).
    if form.listed {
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
        topic: form.topic.clone(),
        member_count: detail.members.len() as i64,
        join_mode: if approval {
            JoinMode::Request
        } else {
            form.join_mode
        },
        request_prompt: None,
        message_required: false,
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
        if let Some(code) = description::validate(&form.description, form.listed) {
            fields.push(("description", description::message(code).into()));
        }
        if validate_language(&form.language, languages).is_some() {
            fields.push(("language", texts::directory_language_required().into()));
        }
        if form.listed && form.topic.is_empty() {
            fields.push(("topic", texts::directory_topic_required().into()));
        }
        let prompt = offers_prompt.then(|| join_question::validate(&form.prompt));
        if let Some(code) = prompt.flatten() {
            fields.push(("request_prompt", join_question::message(code).into()));
        }
        match form
            .listed
            .then(|| validate_tag(&form.tag, &form.tag_emoji))
        {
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
                topic: form.topic.clone(),
                join_mode: form.join_mode,
                tag: form.listed.then(|| form.tag.trim().to_owned()),
                tag_emoji: form.listed.then(|| form.tag_emoji.clone()),
                request_prompt: offers_prompt.then(|| form.prompt.trim().to_owned()),
                message_required: offers_prompt.then_some(form.message_required),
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

/// A labelled select of the form with the error of `field`, and the gap
/// under it. True when another option was picked.
fn select(
    ui: &mut Ui,
    d: &mut Directory,
    field: &'static str,
    title: &str,
    options: &[(String, String)],
    value: &mut String,
) -> bool {
    label(ui, title);
    let id = ui.next_auto_id();
    let edited =
        controls::select_named(ui, ("directory-select", field), Some(title), options, value);
    if edited {
        d.errors.clear_field(field);
    }
    let error = d.errors.field(field);
    if let Some(error) = error {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(error));
        let danger = Theme::of(ui.ctx()).c.danger;
        ui.add_space(space::S1_5);
        controls::paragraph(ui, error, text::META, danger, ui.available_width());
    }
    ui.add_space(space::S5);
    edited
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
        let looks = EmojiButton::status(FIELD, texts::directory_tag_emoji());
        let emoji = &mut form.tag_emoji;
        edited |= status_editor::emoji_field(ui, &looks, button, me, app.images, emoji);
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
pub(super) fn label(ui: &mut Ui, s: &str) {
    let theme = Theme::of(ui.ctx());
    controls::paint(ui, ui.cursor().min, s, text::UI, theme.c.text);
    ui.add_space(layout_unit(text::UI.line_px()) + space::S1_5);
}

/// `Switch` with its label (`.ui-choice-row--between`): 36px (the 4px
/// padding inside the min-height), the label left, the switch right; the
/// whole row toggles it.
pub(super) fn switch(ui: &mut Ui, id: &str, label: &str, on: &mut bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, enabled, *on, label));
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
    let mut changed = controls::place(ui, UiBuilder::new().max_rect(at).id_salt(id), |ui| {
        ui.add(Switch::new(&mut value)).changed()
    });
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
        assert_eq!(validate_language("", &languages()), Some("required"));
        assert_eq!(validate_language("en", &languages()), None);
        assert_eq!(validate_language("xx", &languages()), Some("invalid"));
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
            topic: "art".into(),
            join_mode: JoinMode::Request,
            tag: "FILM".into(),
            tag_emoji: String::new(),
            prompt: "Was baust du?".into(),
            message_required: false,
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
        // The question counts while requests are taken (GEL-150).
        let mut draft = saved.clone();
        draft.prompt = " Was baust du? ".into();
        assert!(!draft.differs(&saved));
        draft.message_required = true;
        assert!(draft.differs(&saved));
        let open = Form {
            join_mode: JoinMode::Open,
            ..saved.clone()
        };
        draft.join_mode = JoinMode::Open;
        assert!(!draft.differs(&open));
    }

    // ------------------------------------------------- drawn, kittest

    use std::sync::Arc;

    use egui::accesskit::{Role, Toggled};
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
        /// The server's fields of GEL-153.
        approval: Value,
        /// The link of Kai's request.
        invite: Value,
    }

    fn settings(listed: bool, description: &str, language: Value, delisted: bool) -> Value {
        json!({
            "listed": listed, "description": description, "language": language,
            "topic": "art", "join_mode": "request", "delisted": delisted, "listed_at": null,
            "request_prompt": null, "message_required": false
        })
    }

    fn owner(settings: Value) -> Stand {
        Stand {
            role: "owner",
            permissions: json!(["manage_server", "moderate_members", "manage_channels"]),
            directory: Some(true),
            settings,
            approval: json!({}),
            invite: Value::Null,
        }
    }

    /// Wohnzimmer as `stand` says, with Kai's request in the queue until it
    /// is answered.
    fn api(stand: Stand, sent: Sent) -> FakeApi {
        let answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        FakeApi::start(true, move |method, path, body| {
            use std::sync::atomic::Ordering;
            let base = format!("/servers/{HOME}");
            let fill = |server: &mut Value| {
                server["role"] = json!(stand.role);
                server["permissions"] = stand.permissions.clone();
                server["description"] = stand.settings["description"].clone();
                for (field, value) in stand.approval.as_object().expect("fields") {
                    server[field] = value.clone();
                }
            };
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
                        ],
                        "topics": []
                    })))
                }
                ("GET", "/directory") if stand.directory == Some(false) => Some(Reply::json(
                    json!({"enabled": false, "languages": [], "topics": []}),
                )),
                ("GET", "/directory") => Some(Reply::error(500, "internal")),
                ("GET", "/servers") => {
                    let mut list = workspace(method, path)?.body;
                    fill(&mut list[0]);
                    Some(Reply::json(list))
                }
                ("GET", p) if p == base => {
                    let mut server = workspace(method, path)?.body;
                    fill(&mut server);
                    Some(Reply::json(server))
                }
                ("GET", p) if p == format!("{base}/listing") => {
                    Some(Reply::json(stand.settings.clone()))
                }
                ("PUT", p) if p == format!("{base}/listing") => {
                    write();
                    let sent: serde_json::Map<String, Value> = serde_json::from_str(body).ok()?;
                    let mut saved = stand.settings.clone();
                    saved.as_object_mut()?.extend(sent);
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
                        "message": "Darf ich mitmachen?", "invite": stand.invite,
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

    /// An 18+ server cannot be listed, and the page says why (GEL-264).
    #[test]
    fn an_18_server_is_not_listed() {
        let _config = TempConfig::new("directory-adult");
        let sent = Sent::default();
        let mut stand = owner(settings(false, "Gemütlich.", json!("de"), false));
        stand.approval = json!({"adult": true, "adult_notice": false});
        let api = api(stand, Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        let note = "Ein 18+-Server steht nicht im Verzeichnis. Schalte zuerst unter Allgemein „18+-Server“ aus.";
        harness.get_by_label(note);
        let listed = harness.get_by_role_and_label(Role::Switch, "Im Verzeichnis zeigen");
        assert!(listed.accesskit_node().is_disabled());
    }

    /// A listed server marked 18+ leaves the directory, and unmarked again
    /// it stays out (GEL-264): the next save does not list it again, with
    /// or without something unsaved from before the mark, also when someone
    /// else did both and the page hears of them at once.
    #[test]
    fn a_server_marked_18_and_unmarked_stays_unlisted() {
        fn toggled(h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> Option<bool> {
            let switch = h.query_all_by_role_and_label(Role::Switch, label).last()?;
            Some(switch.accesskit_node().toggled() == Some(Toggled::True))
        }
        const LISTED: &str = "Im Verzeichnis zeigen";
        for (unsaved, elsewhere) in [(false, false), (true, false), (false, true), (true, true)] {
            let _config = TempConfig::new("directory-remark");
            let sent = Sent::default();
            let log = Arc::clone(&sent);
            // Whether it is 18+, and whether it is listed.
            let held = Arc::new(Mutex::new((false, true)));
            let server = Arc::clone(&held);
            let api = FakeApi::start(true, move |method, path, body| {
                let base = format!("/servers/{HOME}");
                let mut held = server.lock();
                match (method, path) {
                    ("GET", "/directory") => {
                        let languages = json!([{"code": "de", "name": "Deutsch", "listings": 1}]);
                        Some(Reply::json(
                            json!({"enabled": true, "languages": languages, "topics": []}),
                        ))
                    }
                    ("GET", p) if p == format!("{base}/join-requests") => {
                        Some(Reply::json(json!([])))
                    }
                    ("GET", p) if p == format!("{base}/listing") => {
                        let answer = settings(held.1, "Gemütlich.", json!("de"), false);
                        Some(Reply::json(answer))
                    }
                    ("PUT", p) if p == format!("{base}/listing") => {
                        log.lock().push((format!("{method} {path}"), body.into()));
                        let sent: serde_json::Map<String, Value> =
                            serde_json::from_str(body).ok()?;
                        let mut saved = settings(held.1, "Gemütlich.", json!("de"), false);
                        saved.as_object_mut()?.extend(sent);
                        Some(Reply::json(saved))
                    }
                    ("PATCH", p) if p == base => {
                        let adult = serde_json::from_str::<Value>(body).ok()?["adult"] == true;
                        *held = (adult, held.1 && !adult);
                        let mut server = workspace("GET", "/servers")?.body[0].clone();
                        server["adult"] = json!(adult);
                        Some(Reply::json(server))
                    }
                    _ => {
                        let mut reply = workspace(method, path)?;
                        if path == "/servers" {
                            reply.body[0]["adult"] = json!(held.0);
                        } else if path == base {
                            reply.body["adult"] = json!(held.0);
                        }
                        Some(reply)
                    }
                }
            });
            let mut harness = launcher(&api, &route());
            harness.set_size(egui::vec2(1280.0, 6500.0));
            let pick_open = |h: &mut Harness| {
                // The listing's, before the queue's "Offen".
                let open = h.query_all_by_role_and_label(Role::RadioButton, "Offen");
                open.into_iter().next().expect("Offen").click();
                wait_until_idle(h);
            };
            wait_for(&mut harness, "the listing", |h| {
                toggled(h, LISTED) == Some(true)
            });
            if unsaved {
                pick_open(&mut harness);
            }
            if elsewhere {
                *held.lock() = (false, false);
                let app = harness.state_mut().app().expect("the app");
                app.client().refresh_server(HOME.parse().unwrap());
                wait_for(&mut harness, "the listing read again", |h| {
                    toggled(h, LISTED) == Some(false)
                });
            }
            let marks: &[bool] = if elsewhere { &[] } else { &[true, false] };
            for &adult in marks {
                click_last(&mut harness, Role::Switch, "18+-Server");
                wait_for(&mut harness, "the mark", |h| {
                    toggled(h, "18+-Server") == Some(adult)
                });
                wait_until_idle(&mut harness);
                assert_eq!(toggled(&harness, LISTED), Some(false), "18+: {adult}");
            }
            if !unsaved {
                pick_open(&mut harness);
            }
            save(&mut harness);
            let put = format!("PUT /servers/{HOME}/listing");
            wait_for(&mut harness, "the save", |_| api.saw(&put));
            let body: Value = serde_json::from_str(&sent_to(&sent, &put).unwrap()).unwrap();
            assert_eq!(body["listed"], false, "unsaved before: {unsaved}");
            assert_eq!(body["join_mode"], "open");
        }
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
        // The listing's, before the queue's "Offen".
        let open = harness.query_all_by_role_and_label(Role::RadioButton, "Offen");
        open.into_iter().next().expect("Offen").click();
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
                   "language": "de", "topic": "art", "join_mode": "open", "tag": "", "tag_emoji": ""})
        );
        // Saved: the form follows the answer, Speichern waits again.
        wait_for(&mut harness, "the saved form", |h| {
            save_button(h).accesskit_node().is_disabled()
        });
    }

    /// GEL-130: the form edits the server's own description: it starts from
    /// that, not from the listing's answer, follows a save under Allgemein
    /// while its other fields stay unsaved, and Allgemein shows its save.
    #[test]
    fn the_listing_and_allgemein_share_the_description() {
        let _config = TempConfig::new("directory-description");
        let sent = Sent::default();
        let inner = Mutex::new(json!("Filme."));
        let log = Arc::clone(&sent);
        let api = FakeApi::start(true, move |method, path, body| {
            let base = format!("/servers/{HOME}");
            let mut text = inner.lock();
            let write = |body: &str| log.lock().push((format!("{method} {path}"), body.into()));
            if (method, path) == ("GET", "/directory") {
                let languages = json!([{"code": "de", "name": "Deutsch", "listings": 1}]);
                return Some(Reply::json(
                    json!({"enabled": true, "languages": languages, "topics": []}),
                ));
            }
            if path == format!("{base}/join-requests") {
                return Some(Reply::json(json!([])));
            }
            if path == format!("{base}/listing") {
                let mut answer = settings(true, "veraltet", json!("de"), false);
                if method == "PUT" {
                    write(body);
                    let sent: serde_json::Map<String, Value> = serde_json::from_str(body).ok()?;
                    answer.as_object_mut()?.extend(sent);
                    *text = answer["description"].clone();
                }
                return Some(Reply::json(answer));
            }
            if method == "PATCH" {
                write(body);
                *text = serde_json::from_str::<Value>(body).ok()?["description"].clone();
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                server["description"] = text.clone();
                return Some(Reply::json(server));
            }
            let mut reply = workspace(method, path)?;
            if path == "/servers" {
                reply.body[0]["description"] = text.clone();
            } else if path == base {
                reply.body["description"] = text.clone();
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 6500.0));
        fn fields(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Vec<String> {
            h.query_all_by_role_and_label(Role::MultilineTextInput, "Beschreibung")
                .map(|n| n.accesskit_node().value().unwrap_or_default())
                .collect()
        }
        let both = |text: &str| vec![text.to_owned(), text.to_owned()];
        wait_for(&mut harness, "both fields", |h| fields(h) == both("Filme."));
        wait_until_idle(&mut harness);
        let write = |h: &mut Harness, last: bool, text: &str| {
            let field = |h: &Harness, act: &dyn Fn(egui_kittest::Node<'_>)| {
                let mut all =
                    h.query_all_by_role_and_label(Role::MultilineTextInput, "Beschreibung");
                act(if last { all.last() } else { all.next() }.expect("the field"));
            };
            field(h, &|n| n.focus());
            h.step();
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.step();
            field(h, &|n| n.type_text(text));
            wait_until_idle(h);
        };

        // The join mode changed, unsaved; then Allgemein saves its text.
        // The listing's, before the queue's "Offen".
        let open = harness.query_all_by_role_and_label(Role::RadioButton, "Offen");
        open.into_iter().next().expect("Offen").click();
        write(&mut harness, false, "Spiele.");
        let first = harness
            .query_all_by_role_and_label(Role::Button, "Speichern")
            .next()
            .expect("Allgemein's Speichern")
            .rect()
            .center();
        harness.hover_at(first);
        harness.step();
        harness.drag_at(first);
        harness.step();
        harness.drop_at(first);
        wait_for(&mut harness, "the text in both", |h| {
            fields(h) == both("Spiele.")
        });

        write(&mut harness, true, "Musik.");
        save(&mut harness);
        wait_for(&mut harness, "the text in both", |h| {
            fields(h) == both("Musik.")
        });
        let put = sent_to(&sent, &format!("PUT /servers/{HOME}/listing")).expect("the listing");
        let put: Value = serde_json::from_str(&put).unwrap();
        assert_eq!(put["description"], "Musik.");
        assert_eq!(put["join_mode"], "open");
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

    /// GEL-150: a server that takes requests asks a question and requires a
    /// message; one that is open keeps both unsent.
    #[test]
    fn a_server_that_takes_requests_asks_a_question() {
        const PROMPT: &str = "Frage an Anfragende";
        const REQUIRED: &str = "Nachricht erforderlich";
        let field = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_by_role_and_label(Role::TextInput, PROMPT)
                .map(|n| n.accesskit_node().description().unwrap_or_default())
        };
        let _config = TempConfig::new("directory-prompt");
        let listed = settings(true, "Gemütlich.", json!("de"), false);
        let sent = Sent::default();
        let api = api(owner(listed), Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        let mode = |h: &mut Harness, label: &str| {
            let mode = h.query_all_by_role_and_label(Role::RadioButton, label);
            mode.into_iter().next().expect("the mode").click();
            wait_until_idle(h);
        };
        mode(&mut harness, "Offen");
        assert_eq!(field(&harness), None);
        mode(&mut harness, "Auf Anfrage");

        let write = |h: &mut Harness, text: &str| {
            h.get_by_role_and_label(Role::TextInput, PROMPT).focus();
            h.step();
            h.get_by_role_and_label(Role::TextInput, PROMPT)
                .type_text(text);
            wait_until_idle(h);
        };
        let put = format!("PUT /servers/{HOME}/listing");
        write(&mut harness, "Was baust du?");
        click_role(&mut harness, Role::Switch, REQUIRED);
        save(&mut harness);
        wait_for(&mut harness, "the save", |_| api.saw(&put));
        let body: Value = serde_json::from_str(&sent_to(&sent, &put).unwrap()).unwrap();
        assert_eq!(
            (&body["request_prompt"], &body["message_required"]),
            (&json!("Was baust du?"), &json!(true))
        );
        wait_for(&mut harness, "the saved form", |h| {
            save_button(h).accesskit_node().is_disabled()
        });

        write(&mut harness, &"x".repeat(200));
        save(&mut harness);
        wait_until_idle(&mut harness);
        assert!(field(&harness).unwrap().contains("Die Frage ist zu lang."));
        assert_eq!(sent.lock().len(), 1);
    }

    /// GEL-153: where new members need approval the listing takes only
    /// requests, says so instead of offering "Offen", and leaves the stored
    /// choice and the question alone.
    #[test]
    fn a_server_that_needs_approval_lists_on_request() {
        let _config = TempConfig::new("directory-approval");
        let mut listed = settings(true, "Gemütlich.", json!("de"), false);
        listed["join_mode"] = json!("open");
        listed["request_prompt"] = json!("Woher?");
        let sent = Sent::default();
        let mut stand = owner(listed);
        stand.approval = json!({"join_approval": true, "join_request_prompt": "Woher?",
            "join_message_required": false});
        let api = api(stand, Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        harness.get_by_label(
            "Auf Anfrage, weil neue Mitglieder eine Freigabe brauchen. \
             Das stellst du unter Einladungen ein.",
        );
        let auf_anfrage = harness.query_by_role_and_label(Role::RadioButton, "Auf Anfrage");
        assert!(auf_anfrage.is_none());
        // Einladungen has the one question.
        let prompts = harness.query_all_by_role_and_label(Role::TextInput, "Frage an Anfragende");
        assert_eq!(prompts.count(), 1);
        let preview = harness.get_by_role_and_label(Role::Button, "Beitritt anfragen");
        assert!(preview.accesskit_node().is_hidden());

        click_role(&mut harness, Role::Switch, "Im Verzeichnis zeigen");
        wait_until_idle(&mut harness);
        save(&mut harness);
        let put = format!("PUT /servers/{HOME}/listing");
        wait_for(&mut harness, "the save", |_| api.saw(&put));
        let body: Value = serde_json::from_str(&sent_to(&sent, &put).unwrap()).unwrap();
        assert_eq!(body["join_mode"], "open");
        assert!(body.get("request_prompt").is_none(), "{body}");
    }

    /// GEL-153: a request through a link says whose it is.
    #[test]
    fn a_request_through_a_link_names_who_invited() {
        let _config = TempConfig::new("directory-via-invite");
        for (by, label) in [
            (
                json!({"id": KAI, "name": "Mia"}),
                "Kai über Einladung von Mia Darf ich mitmachen?",
            ),
            (Value::Null, "Kai über eine Einladung Darf ich mitmachen?"),
        ] {
            let mut stand = owner(settings(false, "", Value::Null, false));
            // The queue works while the directory is off.
            stand.directory = Some(false);
            stand.invite = json!({"code": "abc", "by": by});
            let api = api(stand, Sent::default());
            let mut harness = launcher(&api, &route());
            harness.set_size(egui::vec2(1280.0, 1400.0));
            open_section(&mut harness);
            wait_for(&mut harness, label, |h| {
                h.query_by_role_and_label(Role::Button, label).is_some()
            });
        }
    }

    /// GEL-98: a listed server's owner sets its tag; unlisted there is
    /// none to set.
    #[test]
    fn a_listed_server_has_a_tag() {
        let field = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all_by_role_and_label(Role::TextInput, "Server-Tag")
                .next()
                .map(|n| n.accesskit_node().description().unwrap_or_default())
        };
        let _config = TempConfig::new("directory-tag");
        let mut listed = settings(true, "Gemütlich.", json!("de"), false);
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

    /// GEL-168: a listed server needs a topic, picked under its language.
    #[test]
    fn a_listed_server_needs_a_topic() {
        const MISSING: &str = "Bitte ein Thema wählen.";
        let error = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            let select = h.get_by_role_and_label(Role::ComboBox, "Thema");
            select.accesskit_node().description()
        };
        let _config = TempConfig::new("directory-topic");
        let mut unlisted = settings(false, "Gemütlich.", json!("de"), false);
        unlisted["topic"] = Value::Null;
        let sent = Sent::default();
        let api = api(owner(unlisted), Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        harness.set_size(egui::vec2(1280.0, 1400.0));
        open_section(&mut harness);
        click_role(&mut harness, Role::Switch, "Im Verzeichnis zeigen");
        wait_until_idle(&mut harness);
        let put = format!("PUT /servers/{HOME}/listing");
        save(&mut harness);
        wait_until_idle(&mut harness);
        assert_eq!(error(&harness).as_deref(), Some(MISSING));
        assert!(!api.saw(&put));

        click_role(&mut harness, Role::ComboBox, "Thema");
        wait_for(&mut harness, "the topics", |h| {
            h.query_by_label("Lernen").is_some()
        });
        crate::app::testkit::click(&mut harness, "Musik");
        wait_until_idle(&mut harness);
        assert_eq!(error(&harness), None);
        save(&mut harness);
        wait_for(&mut harness, "the save", |_| api.saw(&put));
        let body: Value = serde_json::from_str(&sent_to(&sent, &put).unwrap()).unwrap();
        assert_eq!(
            (&body["listed"], &body["topic"]),
            (&json!(true), &json!("music"))
        );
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
    /// anchor row for the owner and says so in place of the listing; the
    /// requests that wait can still be answered (GEL-146).
    #[test]
    fn a_switched_off_directory_leaves_the_requests() {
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
        harness.get_by_role_and_label(Role::Button, "Annehmen");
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
            approval: json!({}),
            invite: Value::Null,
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
            approval: json!({}),
            invite: Value::Null,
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
    /// `a_switched_off_directory_leaves_the_requests`.
    #[test]
    fn the_section_is_for_the_owner_and_moderators_once_answered() {
        let _config = TempConfig::new("directory-gated");
        for stand in [
            Stand {
                role: "member",
                permissions: json!([]),
                directory: Some(true),
                settings: settings(false, "", Value::Null, false),
                approval: json!({}),
                invite: Value::Null,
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
