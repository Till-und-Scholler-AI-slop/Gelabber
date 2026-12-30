//! "Verzeichnis" (web pages/ServerDirectory.tsx, #520): the owner's switch
//! that lists the server, and while it is on the row as Entdecken shows it
//! and the choices under it. A choice applies at once, but a listing that
//! still misses something waits with the page's bar.

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    ApiError, DirectoryLanguage, JoinMode, Listing, ListingSettings, ListingSettingsBody, Server,
    ServerDetail,
};
use gelabber_i18n::{discovery, server_settings as texts, servers};
use uuid::Uuid;

use super::pages::Page;
use super::{Load, State, View, description, join_question};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::measure;
use crate::screens::settings::controls;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, mix, space};
use crate::widgets::field::layout_unit;
use crate::widgets::{Button, Switch, snap};

/// `TAG_MIN` and `TAG_MAX`.
const TAG_CHARS: std::ops::RangeInclusive<usize> = 2..=4;
/// The form's fields in focus order, for a refused save.
const FIELDS: [&str; 6] = [
    "listed",
    "description",
    "language",
    "topic",
    "join_mode",
    "request_prompt",
];

/// The page's draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Form {
    pub listed: bool,
    /// Empty until a language is picked.
    pub language: String,
    /// Empty until a topic is picked (GEL-168).
    pub topic: String,
    pub join_mode: JoinMode,
    /// The question to who asks to join (GEL-150), empty for none.
    pub prompt: String,
    pub message_required: bool,
}

impl Form {
    /// What a request is asked is the server's own: Einladungen edits it
    /// too (GEL-153).
    pub fn of(settings: &ListingSettings, server: &Server) -> Self {
        Self {
            listed: settings.listed,
            language: settings.language.clone().unwrap_or_default(),
            topic: settings.topic.clone().unwrap_or_default(),
            join_mode: settings.join_mode,
            prompt: server.join_request_prompt.clone().unwrap_or_default(),
            message_required: server.join_message_required,
        }
    }

    /// Whether the choices, which apply at once, are others; what a request
    /// has to say counts only while there are requests.
    fn chose(&self, saved: &Self) -> bool {
        self.listed != saved.listed
            || self.language != saved.language
            || self.topic != saved.topic
            || self.join_mode != saved.join_mode
            || (self.join_mode == JoinMode::Request
                && self.message_required != saved.message_required)
    }

    /// Whether the question is another one.
    fn asks(&self, saved: &Self) -> bool {
        self.join_mode == JoinMode::Request && self.prompt.trim() != saved.prompt
    }

    pub fn differs(&self, saved: &Self) -> bool {
        self.chose(saved) || self.asks(saved)
    }

    /// The fields that keep it from being saved, with why.
    fn refused(&self, server: &Server, languages: &[DirectoryLanguage]) -> Vec<(&str, String)> {
        let mut fields: Vec<(&str, String)> = Vec::new();
        if let Some(code) = description::validate(&server.description, self.listed) {
            fields.push(("description", description::message(code).into()));
        }
        if validate_language(&self.language, languages).is_some() {
            fields.push(("language", texts::directory_language_required().into()));
        }
        if self.listed && self.topic.is_empty() {
            fields.push(("topic", texts::directory_topic_required().into()));
        }
        if self.offers_prompt(server)
            && let Some(code) = join_question::validate(&self.prompt)
        {
            fields.push(("request_prompt", join_question::message(code).into()));
        }
        fields
    }

    /// Where every way in takes a request (GEL-153), what one is asked is
    /// edited with that setting.
    fn offers_prompt(&self, server: &Server) -> bool {
        !server.join_approval && self.join_mode == JoinMode::Request
    }

    fn body(&self, server: &Server) -> ListingSettingsBody {
        let prompt = self.offers_prompt(server);
        ListingSettingsBody {
            listed: self.listed,
            description: server.description.clone(),
            language: self.language.clone(),
            topic: self.topic.clone(),
            join_mode: self.join_mode,
            tag: None,
            tag_emoji: None,
            request_prompt: prompt.then(|| self.prompt.trim().to_owned()),
            message_required: prompt.then_some(self.message_required),
        }
    }
}

/// The body that gives the listed `server` another tag (GEL-98) and leaves
/// the rest of its listing.
pub(super) fn tag_body(
    settings: &ListingSettings,
    server: &Server,
    tag: &str,
    emoji: &str,
) -> ListingSettingsBody {
    ListingSettingsBody {
        tag: Some(tag.trim().to_owned()),
        tag_emoji: Some(emoji.to_owned()),
        ..Form::of(settings, server).body(server)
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

/// The page's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Directory {
    settings: Option<Result<ListingSettings, ApiError>>,
    settings_load: Load<ListingSettings>,
    /// The server's 18+ mark and its description when the settings were
    /// read (GEL-264), and which read of the server it is from.
    read_at: Option<(bool, u64)>,
    /// The draft; `None` follows what the server holds.
    form: Option<Form>,
    errors: FormErrors,
    save: Option<Save>,
}

struct Save {
    /// Asked for with the bar, not by a choice.
    bar: bool,
    sent: Form,
    answer: Pending<Result<ListingSettings, ApiError>>,
}

impl Directory {
    /// Whether the page holds something the bar has to save. A choice on
    /// its way does not.
    pub(super) fn unsaved(&self, server: &Server) -> bool {
        let (Some(form), Some(Ok(settings))) = (&self.form, &self.settings) else {
            return false;
        };
        let saved = Form::of(settings, server);
        match &self.save {
            Some(save) if !save.bar => form.asks(&saved),
            _ => form.differs(&saved),
        }
    }

    pub(super) fn saving(&self) -> bool {
        self.save.as_ref().is_some_and(|save| save.bar)
    }

    pub(super) fn refusal(&self) -> Option<&str> {
        self.errors.form.as_deref()
    }

    pub(super) fn discard(&mut self) {
        self.form = None;
        self.errors = FormErrors::default();
    }

    /// The listing the server holds, once read.
    pub(super) fn listing(&self) -> Option<&ListingSettings> {
        self.settings.as_ref()?.as_ref().ok()
    }

    /// Saves the draft, or marks what is missing.
    pub(super) fn save(&mut self, app: &AppCtx, view: &View<'_>) {
        let server = &view.detail.server;
        let Some(form) = self.form.clone().filter(|_| self.save.is_none()) else {
            return;
        };
        let refused = form.refused(server, view.languages);
        if refused.is_empty() {
            self.send(app, server, form, true);
        } else {
            self.errors.set_fields(refused);
        }
    }

    fn send(&mut self, app: &AppCtx, server: &Server, sent: Form, bar: bool) {
        self.errors = FormErrors::default();
        let http = app.client.http().clone();
        let (id, body) = (server.id, sent.body(server));
        let answer = Pending::spawn(app.client, async move {
            http.put_listing_settings(id, &body).await
        });
        self.save = Some(Save { bar, sent, answer });
    }

    /// The listing the server holds now.
    pub(super) fn listing_saved(
        &mut self,
        ctx: &egui::Context,
        app: &AppCtx,
        server: Uuid,
        settings: ListingSettings,
    ) {
        app.client.listing_saved(server, &settings);
        self.settings = Some(Ok(settings));
        crate::screens::discover::listing_saved(ctx);
    }

    fn reload(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.settings_load = Some(Pending::spawn(app.client, async move {
            http.listing_settings(server).await
        }));
    }

    /// Loads the listing for its owner (`reads`) and takes the answers.
    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, detail: &ServerDetail, reads: bool) {
        let server = detail.server.id;
        if !reads {
            return;
        }
        // The mark takes the server out of the directory (GEL-264); one set
        // and gone again meanwhile leaves only another read of the server
        // behind.
        let read = app.client.with_state(|s| s.detail_read(server));
        let read_at = Some((detail.server.adult, read));
        if self.read_at != read_at {
            self.read_at = read_at;
            self.reload(app, server);
        }
        if let Some(result) = poll(&mut self.settings_load) {
            // A draft that left the switch alone follows.
            if let (Some(form), Some(Ok(before)), Ok(now)) =
                (&mut self.form, &self.settings, &result)
                && form.listed == before.listed
            {
                form.listed = now.listed;
            }
            self.settings = Some(result);
        }
        if let Some(save) = &mut self.save
            && let Some(result) = save.answer.take()
        {
            let sent = save.sent.clone();
            let bar = save.bar;
            self.save = None;
            match result {
                Ok(settings) => {
                    self.listing_saved(ui.ctx(), app, server, settings);
                    if self.form.as_ref() == Some(&sent) {
                        self.form = None;
                    }
                }
                Err(e) => {
                    let failure = Failure::from_api(&e);
                    description::refused(&mut self.errors, &failure, &FIELDS);
                    if !bar && self.errors.fields.is_empty() {
                        // No field says it: the choice goes back.
                        self.discard();
                        app.toasts
                            .failure(servers::error_server_not_saved(), None, &e);
                    }
                }
            }
        }
        // It stays out when the mark goes: neither what was read before nor
        // an unsaved draft lists it again.
        if detail.server.adult {
            if let Some(Ok(settings)) = &mut self.settings {
                settings.listed = false;
            }
            if let Some(form) = &mut self.form {
                form.listed = false;
            }
        }
        if self.settings_load.is_some() || self.save.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

/// The page; true once Enter in the question's field asks to save.
pub(super) fn section(ui: &mut Ui, app: &mut AppCtx, st: &mut State, view: &View<'_>) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    if view.directory == Some(false) {
        let (id, note) = ("directory-off", texts::directory_off());
        let role = egui::Role::Label;
        controls::read_paragraph(ui, id, role, note, controls::HINT, c.muted, width);
        return false;
    }
    let (server, d) = (&view.detail.server, &mut st.directory);
    let settings = match &d.settings {
        Some(Ok(settings)) => settings.clone(),
        Some(Err(_)) => {
            let pending = d.settings_load.is_some();
            if crate::widgets::load_error(ui, texts::directory_load_failed(), pending) && !pending {
                d.reload(app, server.id);
            }
            return false;
        }
        None => {
            controls::hint(ui, texts::directory_loading());
            return false;
        }
    };
    if settings.delisted {
        delisted(ui, app, &settings);
        ui.add_space(space::S6);
    }
    let saved = Form::of(&settings, server);
    let approval = server.join_approval;
    if approval && let Some(form) = &mut d.form {
        form.prompt.clone_from(&saved.prompt);
        form.message_required = saved.message_required;
    }
    let mut form = d.form.clone().unwrap_or_else(|| saved.clone());
    let before = form.clone();
    let mut submitted = false;
    ui.add_enabled_ui(d.save.is_none(), |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        controls::switch_row(
            ui,
            "directory-listed",
            controls::Named::new(texts::directory_listed())
                .hint(server.adult.then(texts::directory_adult)),
            &mut form.listed,
            server.adult,
        );
        if form.listed {
            ui.add_space(space::S6);
            if listed(ui, app, d, view, &mut form) {
                st.go = Some(Page::Profile);
            }
            if form.offers_prompt(server) {
                ui.add_space(space::S6);
                let (prompt, required) = (&mut form.prompt, &mut form.message_required);
                let (id, errors) = ("directory", &mut d.errors);
                let change =
                    join_question::fields(ui, id, prompt, required, errors, "request_prompt");
                if change.prompt {
                    d.errors.clear_field("request_prompt");
                }
                submitted = change.submitted;
            }
        }
    });
    if form != before {
        for (field, changed) in [
            ("listed", form.listed != before.listed),
            ("description", form.listed != before.listed),
            ("language", form.language != before.language),
            ("topic", form.topic != before.topic),
            ("join_mode", form.join_mode != before.join_mode),
        ] {
            if changed {
                d.errors.clear_field(field);
            }
        }
    }
    let chosen = form.chose(&before);
    d.form = (form != saved).then(|| form.clone());
    if chosen && form.chose(&saved) && d.save.is_none() {
        // The question stays as it is saved until the bar saves it.
        let sent = Form {
            prompt: saved.prompt,
            ..form
        };
        // Switched off, the server needs none of it.
        let refused = sent.refused(server, view.languages);
        if refused.is_empty() {
            d.send(app, server, sent, false);
        }
    }
    submitted
}

/// The listed server's row and its choices; true once its description is to
/// be edited.
fn listed(ui: &mut Ui, app: &AppCtx, d: &mut Directory, view: &View<'_>, form: &mut Form) -> bool {
    let detail = view.detail;
    let server = &detail.server;
    let approval = server.join_approval;
    let preview = Listing {
        server_id: server.id,
        name: server.name.clone(),
        icon_url: server.icon_url.clone(),
        description: server.description.clone(),
        language: form.language.clone(),
        topic: form.topic.clone(),
        member_count: detail.people() as i64,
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
    let c = Theme::of(ui.ctx()).c;
    let top = ui.cursor().min;
    let width = ui.available_width();
    crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
    ui.add_space(1.0);
    crate::screens::discover::preview(ui, app, &preview, view.languages);
    ui.add_space(space::S2);
    let missing = d.errors.field("description").map(str::to_owned);
    if let Some(error) = &missing {
        let (id, role) = ("directory-description-missing", egui::Role::Alert);
        controls::read_paragraph(ui, id, role, error, text::META, c.danger, width);
        ui.add_space(space::S2);
    }
    let edit = Button::new(texts::directory_edit_description()).small();
    let edit = controls::row(ui, 0.0, 32.0, |ui| ui.add(edit));
    super::lead_to(&mut d.errors, &["listed", "description"], &edit);
    let edit = edit.clicked();
    ui.add_space(space::S6);

    // The languages the directory names, "Sprache wählen" until one is
    // picked.
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::directory_language_pick().to_owned()))
            .chain(
                view.languages
                    .iter()
                    .map(|l| (l.code.clone(), l.name.clone())),
            )
            .collect();
    let title = texts::directory_language();
    select(ui, d, "language", title, &options, &mut form.language);

    // Thema (GEL-168).
    let topics = discovery::TOPICS.into_iter();
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::directory_topic_pick().to_owned()))
            .chain(topics.filter_map(|key| Some((key.into(), discovery::topic(key)?.into()))))
            .collect();
    let title = texts::directory_topic();
    select(ui, d, "topic", title, &options, &mut form.topic);

    label(ui, texts::directory_join_mode());
    if approval {
        let note = texts::directory_join_approval();
        let (id, role) = ("directory-join-approval", egui::Role::Label);
        controls::read_paragraph(ui, id, role, note, text::META, c.muted, width);
        return edit;
    }
    let modes = [JoinMode::Open, JoinMode::Request];
    let names = [
        texts::directory_join_open(),
        texts::directory_join_request(),
    ];
    let current = modes.iter().position(|mode| *mode == form.join_mode);
    let id = "directory-join-mode";
    if let Some(i) = controls::chips(ui, id, &names, current.unwrap_or(0), 32.0) {
        form.join_mode = modes[i];
    }
    edit
}

/// Why the operator took the server out, and until when (GEL-176).
fn delisted(ui: &mut Ui, app: &AppCtx, settings: &ListingSettings) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let top = ui.cursor().min;
    let background = ui.painter().add(egui::Shape::Noop);
    let inset = space::S3;
    let inner = Rect::from_min_size(
        top + vec2(inset, inset),
        vec2(width - 2.0 * inset, f32::INFINITY),
    );
    let mut note = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    note.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let (id, role) = ("directory-delisted", egui::Role::Label);
    let said = texts::directory_delisted();
    let width_in = inner.width();
    controls::read_paragraph(&mut note, id, role, said, text::BODY, c.text, width_in);
    if let Some(delisting) = &settings.delisting {
        // The page is the owner's, who got the mail to reply to.
        measure::show(&mut note, app, delisting, true, c.text);
    }
    let rect = Rect::from_min_max(top, pos2(top.x + width, note.min_rect().bottom() + inset));
    ui.painter().set(
        background,
        egui::epaint::RectShape::new(
            snap(ui.ctx(), rect),
            corner(theme.radius.sm),
            mix(c.bg, c.warning, 0.10),
            Stroke::new(1.0, mix(c.bg, c.warning, 0.40)),
            StrokeKind::Inside,
        ),
    );
    ui.advance_cursor_after_rect(rect);
}

/// A labelled select with the error of `field`, and the gap under it.
fn select(
    ui: &mut Ui,
    d: &mut Directory,
    field: &'static str,
    title: &str,
    options: &[(String, String)],
    value: &mut String,
) {
    label(ui, title);
    let id = ui.next_auto_id();
    controls::select_named(ui, ("directory-select", field), Some(title), options, value);
    if let Some(select) = ui.ctx().read_response(id) {
        super::lead_to(&mut d.errors, &[field], &select);
    }
    if let Some(error) = d.errors.field(field) {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(error));
        let danger = Theme::of(ui.ctx()).c.danger;
        ui.add_space(space::S2);
        controls::paragraph(ui, error, text::META, danger, ui.available_width());
    }
    ui.add_space(space::S6);
}

/// `.ui-label` over a field, and the field's 6px gap under it.
pub(super) fn label(ui: &mut Ui, s: &str) {
    let theme = Theme::of(ui.ctx());
    controls::paint(ui, ui.cursor().min, s, text::UI, theme.c.text);
    ui.add_space(layout_unit(text::UI.line_px()) + space::S2);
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
