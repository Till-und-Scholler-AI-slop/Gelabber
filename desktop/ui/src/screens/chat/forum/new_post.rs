//! "Neuer Beitrag": the title and the text, written where they will stand,
//! with files and tags. It stays until the post is there, which then opens.

use std::collections::{HashMap, HashSet};

use egui::{Id, Rect, Ui, Vec2, pos2, vec2};
use gelabber_client::store::rejected_uploads;
use gelabber_client::{
    ApiError, AttachmentLimits, Channel, ChannelKind, NewPost, OpState, OutgoingFile,
    POST_TITLE_MAX, Permission, Publication, ServerDetail, State, new_post_op,
};
use gelabber_i18n::{chat, common, forums as texts, server_settings};
use uuid::Uuid;

use super::{chips, edit};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::platform::files::{PickedMany, pick_many};
use crate::rules::{Failure, FormErrors, attachment_message, field_message};
use crate::screens::auth::form_error;
use crate::screens::chat::alt_text::{AltDialog, AltOutcome, AltTarget, normalised};
use crate::screens::chat::composer::{self, AttachedChips, CONTENT_MAX};
use crate::screens::chat::content::{self, Mentions, RoleTag};
use crate::screens::chat::emoji::{self, PickerEvent, PickerState};
use crate::screens::chat::mass_mention::{self, Answer, Question, Reach};
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::message_text::{Look, MessageText, Shown};
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::screens::chat::topic::{self, Topic};
use crate::screens::chat::{alt_text, attachment_limits, emoji_usage, files};
use crate::screens::settings::prefs;
use crate::screens::shell::welcome;
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::field::FieldOutput;
use crate::widgets::modal::ModalWidth;
use crate::widgets::{Button, IconButton, Modal, TextField, announce, filled};

const FIELDS: [&str; 3] = ["title", "content", "tag_ids"];
const TEXT_HEIGHT: f32 = 116.0;
/// In a window too low for the whole dialog: the files stay in sight.
const TEXT_HEIGHT_LOW: f32 = 28.0;
const LOW: f32 = 480.0;
/// A few lines; more of it scrolls.
const GUIDELINE_MAX: f32 = 92.0;
/// The length shows from here on.
const COUNT_FROM: usize = 1800;

/// The post as it is written.
pub struct Draft {
    pub server: Uuid,
    forum: Uuid,
    title: String,
    text: MessageText,
    tags: Vec<Uuid>,
    files: Files,
    errors: FormErrors,
    /// What was sent last: sent again unchanged it keeps its nonce, so a
    /// lost answer does not make two posts of it.
    attempt: Option<NewPost>,
    /// While it is on its way; the post stops when the dialog goes.
    sending: Option<Publication>,
    /// The question whether the text should notify so many people.
    asked: Option<Question>,
    picker: Option<PickerState>,
    /// The guideline's spoilers that were opened.
    revealed: HashSet<usize>,
}

/// The files to attach, as the composer has them.
#[derive(Default)]
struct Files {
    attached: Vec<OutgoingFile>,
    chosen: Option<PickedMany>,
    loading: Vec<files::Loading>,
    /// Which were left out, and why.
    note: Option<String>,
    rows: usize,
    edited: Option<AltDialog>,
}

impl Files {
    /// Starts to read what was chosen, dropped or pasted.
    fn take(&mut self, ctx: &egui::Context, limits: AttachmentLimits) {
        let mut sources = Vec::new();
        let picked = self.chosen.as_ref().and_then(|slot| slot.lock().take());
        if let Some(paths) = picked {
            self.chosen = None;
            sources.extend(paths.into_iter().map(files::Source::Path));
        }
        crate::drops::form_takes(ctx);
        ctx.input(|i| {
            for file in &i.raw.dropped_files {
                sources.push(files::Source::Path(file.path().to_path_buf()));
            }
            for event in &i.events {
                if let egui::Event::PasteImage(image) = event {
                    sources.push(files::Source::Pasted(image.clone()));
                }
            }
        });
        if !sources.is_empty() {
            let now = chrono::Utc::now();
            self.loading.push(files::load(ctx, sources, now, limits));
        }
    }

    /// Attaches the files that are read by now; true when some were.
    fn arrive(&mut self, limits: AttachmentLimits) -> bool {
        let mut arrived = false;
        while let Some((next, mut notes)) = self.loading.first().and_then(|l| l.lock().take()) {
            self.loading.remove(0);
            notes.extend(files::add_files(&mut self.attached, next, limits));
            self.note = (!notes.is_empty()).then(|| notes.join(" "));
            arrived = true;
        }
        arrived
    }

    fn show(&mut self, ui: &mut Ui) {
        if !self.attached.is_empty() {
            let width = ui.available_width();
            let height = composer::chips_height(self.rows);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
            let id = Id::unique("gelabber-new-post-files");
            let AttachedChips {
                rows,
                remove,
                describe,
            } = composer::attached_chips(ui, &self.attached, rect.min, width, id);
            if let Some(i) = describe {
                self.edited = Some(AltDialog::composer(i, &self.attached[i]));
            }
            if let Some(i) = remove {
                self.attached.remove(i);
                self.note = None;
            }
            if rows != self.rows {
                self.rows = rows;
                ui.ctx().request_repaint();
            }
        }
        if let Some(note) = &self.note {
            let c = Theme::of(ui.ctx()).c;
            let line = text::label(ui, note, text::META, c.danger);
            announce(&line, egui::Role::Status, note);
        }
    }

    /// "Anhang bearbeiten" over the dialog.
    fn edit(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.edited else {
            return;
        };
        match alt_text::show(ctx, dialog) {
            AltOutcome::Open => return,
            AltOutcome::Close => {}
            AltOutcome::Save {
                name,
                text,
                spoiler,
            } => {
                if let AltTarget::Composer(i) = dialog.target
                    && let Some(file) = self.attached.get_mut(i)
                {
                    file.filename = name;
                    file.description = normalised(&text);
                    file.spoiler = spoiler;
                }
            }
        }
        self.edited = None;
    }
}

impl Draft {
    pub fn new(server: Uuid, forum: Uuid) -> Self {
        Self {
            server,
            forum,
            title: String::new(),
            text: MessageText::default(),
            tags: Vec::new(),
            files: Files::default(),
            errors: FormErrors::default(),
            attempt: None,
            sending: None,
            asked: None,
            picker: None,
            revealed: HashSet::new(),
        }
    }

    /// Lets a test hold a file while it is read.
    #[cfg(test)]
    pub(crate) fn reads(&mut self, file: files::Loading) {
        self.files.loading.push(file);
    }

    fn dirty(&self) -> bool {
        !self.title.trim().is_empty()
            || self.text.dirty()
            || !self.tags.is_empty()
            || !self.files.attached.is_empty()
            || !self.files.loading.is_empty()
    }

    /// Takes the answer: the post once it is there.
    fn answered(&mut self, app: &AppCtx) -> Option<Uuid> {
        self.sending.as_ref()?;
        let nonce = self.attempt.as_ref()?.nonce;
        let key = new_post_op(nonce);
        let (created, op, limits) = app.client.with_state(|s| {
            let created = s.created_post.filter(|(of, _)| *of == nonce);
            (created, s.op(&key).cloned(), attachment_limits(s))
        });
        if let Some((_, post)) = created {
            return Some(post);
        }
        if let Some(OpState::Failed(error)) = op {
            app.client.clear_op(key);
            self.sending = None;
            edit::refresh_tags(app, self.server, &error);
            let files = self.attempt.as_ref().map_or(&[][..], |last| &last.files);
            match refused_files(&error, files, limits) {
                Some(why) => self.errors.form = Some(why),
                None => self
                    .errors
                    .from_failure(&Failure::from_api(&error), &FIELDS),
            }
        }
        None
    }

    /// Whom `text` notifies all at once, where the author is asked first.
    fn reach(&self, app: &AppCtx, text: &str) -> Option<Reach> {
        app.client.with_state(|s| {
            let detail = s.detail(self.server)?;
            if !detail.server.can(Permission::MentionEveryone) {
                return None;
            }
            let members = mentions::server_members(detail);
            let audience = mentions::mentionable(detail, s.forum(self.forum)?);
            let presence = s.presence.get(&self.server);
            let online: Option<HashSet<Uuid>> = presence.map(|p| p.keys().copied().collect());
            let me = s.me().map(|me| me.id);
            mass_mention::reach(text, &members, &audience, me, online.as_ref())
        })
    }

    /// The question over the buttons; true once it is answered with "Senden".
    fn ask(&mut self, ui: &mut Ui, field: Id) -> bool {
        let typed = self.text.typed().unwrap_or_default();
        self.asked.take_if(|asked| asked.draft != typed);
        let Some(asked) = &mut self.asked else {
            return false;
        };
        let size = vec2(ui.available_width(), asked.height());
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let answer = asked.show(ui, rect.min, rect.width(), Id::unique("new-post-ask"));
        if answer.is_some() {
            self.asked = None;
            ui.memory_mut(|m| m.request_focus(field));
            ui.ctx().request_repaint();
        }
        answer == Some(Answer::Send)
    }

    /// Whether nothing is missing that a post in `forum` needs.
    fn complete(&self, forum: &Channel, text: &Shown) -> bool {
        let gallery = is_gallery(forum);
        let content = !self.files.attached.is_empty() || !gallery && !text.wire.is_empty();
        content
            && (gallery || filled(&[&self.title]))
            && (!needs_tag(forum) || !self.tags.is_empty())
    }

    /// Checks what is written and sends it; `confirmed` once the author
    /// said that it may notify so many people.
    fn submit(&mut self, app: &AppCtx, forum: &Channel, text: &Shown, confirmed: bool) {
        let mut wrong = Vec::new();
        let gallery = is_gallery(forum);
        if self.title.trim().is_empty() && !gallery {
            wrong.push(("title", field_message("title", "required")));
        }
        if let Some(code) = text.code {
            wrong.push(("content", field_message("content", code)));
        } else if gallery && self.files.attached.is_empty() {
            wrong.push(("content", texts::new_file_required().to_owned()));
        } else if text.wire.is_empty() && self.files.attached.is_empty() {
            wrong.push(("content", texts::new_text_required().to_owned()));
        }
        if needs_tag(forum) && self.tags.is_empty() {
            wrong.push(("tag_ids", texts::new_tags_required().to_owned()));
        }
        if !wrong.is_empty() {
            self.errors.set_fields(wrong);
            return;
        }
        let reach = self.reach(app, &text.wire).filter(|_| !confirmed);
        if let Some(reach) = reach {
            let typed = self.text.typed().unwrap_or_default().to_owned();
            self.asked = Some(Question::new(typed, reach, None));
            return;
        }
        let mut post = NewPost {
            forum: self.forum,
            title: self.title.trim().to_owned(),
            tag_ids: self.tags.clone(),
            content: text.wire.clone(),
            files: self.files.attached.clone(),
            nonce: Uuid::nil(),
        };
        let again = self.attempt.take().filter(|last| {
            post.nonce = last.nonce;
            *last == post
        });
        if again.is_none() {
            post.nonce = Uuid::new_v4();
        }
        self.errors = FormErrors::default();
        self.attempt = Some(post.clone());
        self.sending = Some(app.client.create_post(post));
    }
}

/// What the server has against the post's files, which have no field that
/// could say it: by the file where it names one.
fn refused_files(
    error: &ApiError,
    files: &[OutgoingFile],
    limits: AttachmentLimits,
) -> Option<String> {
    if let Some(rejected) = rejected_uploads(error) {
        let named = rejected.iter().filter_map(|(index, field, code)| {
            let file = files.get((*index)?)?;
            Some(format!("{}: {}", file.filename, field_message(field, code)))
        });
        let named = named.collect::<Vec<_>>().join(" ");
        return Some(match named.is_empty() {
            // The uploads are gone, or not what was announced.
            true => chat::send_upload_failed().to_owned(),
            false => named,
        });
    }
    let fields = Failure::from_api(error).fields;
    if fields.is_empty() || fields.keys().any(|f| FIELDS.contains(&f.as_str())) {
        return None;
    }
    let said = fields.iter();
    let said = said.map(|(field, code)| attachment_message(field, code, limits));
    Some(said.collect::<Vec<_>>().join(" "))
}

/// A post there needs a file, and neither title nor text (GEL-276).
fn is_gallery(forum: &Channel) -> bool {
    forum.kind == ChannelKind::Media
}

fn needs_tag(forum: &Channel) -> bool {
    forum.require_tag && !forum.tags.is_empty()
}

/// Whom and what a text on the server can name.
struct Named {
    /// Who reads the forum, the roles, channels and emoji.
    offered: Vec<Member>,
    names: HashMap<String, String>,
    roles: HashMap<Uuid, RoleTag>,
    channels: mentions::Channels,
}

impl Named {
    fn of(s: &State, detail: &ServerDetail, forum: &Channel) -> Self {
        let members = mentions::server_members(detail);
        Self {
            names: mentions::shown_names(&members, s),
            offered: Member::with_nicknames(mentions::mentionable(detail, forum), s),
            roles: content::role_tags(detail),
            channels: mentions::known_channels(s),
        }
    }
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &mut AppCtx, draft: &mut Draft) -> bool {
    if let Some(post) = draft.answered(app) {
        app.nav.navigate(&format!("/s/{}/c/{post}", draft.server));
        return false;
    }
    // A forum that is gone takes its dialog along.
    let Some((detail, forum, named, me, limits)) = app.client.with_state(|s| {
        let detail = s.detail(draft.server)?.clone();
        let forum = s.forum(draft.forum)?.clone();
        let named = Named::of(s, &detail, &forum);
        Some((detail, forum, named, s.me()?.id, attachment_limits(s)))
    }) else {
        return false;
    };
    let ctx = ui.ctx().clone();
    draft
        .tags
        .retain(|id| forum.tags.iter().any(|tag| tag.id == *id));
    let attaches = detail.server.can(Permission::SendFiles);
    let covered = draft.files.edited.is_some() || draft.picker.is_some();
    let asks = draft.asked.as_ref().is_some_and(Question::takes_esc);
    if attaches && !covered {
        draft.files.take(&ctx, limits);
    }
    if draft.files.arrive(limits) {
        draft.errors.clear_field("content");
    }
    let gallery = is_gallery(&forum);
    let mut done = false;
    let output = Modal::new("new-post", texts::list_new())
        .width(ModalWidth::Wide)
        .dirty(draft.dirty())
        .covered(covered || asks || draft.text.takes_esc())
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = space::S3;
                guideline(ui, app, &detail, &forum, &named, &mut draft.revealed);
                let (field, text) = ui
                    .vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let field = titled(ui, draft, gallery);
                        (field, written(ui, app, draft, &named, me, gallery))
                    })
                    .inner;
                let needs_file = gallery && draft.files.attached.is_empty();
                tools(ui, &ctx, draft, attaches, needs_file, text.length);
                draft.files.show(ui);
                if !forum.tags.is_empty() {
                    tags(ui, draft, &forum);
                }
                form_error(ui, &draft.errors);
                let confirmed = draft.ask(ui, text.id);
                let mut submit = field.submitted || confirmed;
                crate::widgets::modal::footer(ui, |ui| {
                    let pending = if draft.sending.is_some() {
                        Some(texts::new_submitting())
                    } else {
                        // The post would go out without them.
                        (!draft.files.loading.is_empty()).then_some(common::loading())
                    };
                    let button = Button::new(texts::new_submit())
                        .primary()
                        .needs(draft.complete(&forum, &text))
                        .pending(pending);
                    let pressed = ui.add(button).clicked();
                    if field.submitted && !pressed {
                        // Enter asks: "Senden" shows that Enter answers.
                        crate::widgets::set_keyboard_focus(ui.ctx(), true);
                    }
                    submit |= pressed;
                    done = ui.add(Button::new(common::cancel()).ghost()).clicked();
                });
                let ready = draft.sending.is_none() && draft.files.loading.is_empty();
                if submit && ready && draft.errors.cooldown() == 0 {
                    draft.submit(app, &forum, &text, confirmed);
                    ui.ctx().request_repaint();
                    if draft.errors.focus.as_deref() == Some("content") {
                        ui.memory_mut(|m| m.request_focus(text.id));
                    }
                }
            },
            None,
        );
    if !output.close_requested && !done {
        draft.files.edit(&ctx);
        let own = OwnEmoji {
            list: &detail.emoji,
            images: app.images,
        };
        pick_emoji(&ctx, draft, own, me);
        return true;
    }
    false
}

fn guideline(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    forum: &Channel,
    named: &Named,
    revealed: &mut HashSet<usize>,
) {
    let Some(text) = forum.topic.as_deref() else {
        return;
    };
    let every_role: Vec<Uuid> = named.roles.keys().copied().collect();
    let topic = Topic {
        channel: forum.id,
        text,
        guideline: true,
        mentions: Mentions {
            names: &named.names,
            roles: &named.roles,
            channels: &named.channels,
            me: None,
            everyone: false,
            mentions: &[],
            mention_roles: &every_role,
            replied: None,
            own: Some(OwnEmoji {
                list: &detail.emoji,
                images: app.images,
            }),
            spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(false),
        },
        revealed,
        copied: None,
    };
    if let Some(action) = topic::plain(ui, &topic, GUIDELINE_MAX) {
        welcome::act(ui, app, action, revealed);
    }
}

fn titled(ui: &mut Ui, draft: &mut Draft, gallery: bool) -> FieldOutput {
    let placeholder = if gallery {
        texts::new_title_optional()
    } else {
        texts::new_title_label()
    };
    let field = TextField::new("new-post-title", &mut draft.title)
        .bare(text::TITLE_SM)
        .placeholder(placeholder)
        .autofocus(true)
        .char_limit(POST_TITLE_MAX)
        .error(draft.errors.field("title"))
        .show(ui);
    if field.response.changed() {
        draft.errors.clear_field("title");
    }
    field
}

fn written(
    ui: &mut Ui,
    app: &AppCtx,
    draft: &mut Draft,
    named: &Named,
    me: Uuid,
    gallery: bool,
) -> Shown {
    let look = Look {
        id: Id::unique("new-post-text"),
        field: "content",
        label: if gallery {
            texts::new_text_optional()
        } else {
            texts::new_text_label()
        },
        hint: "",
        bare: true,
        max: CONTENT_MAX,
        gap: 0.0,
        min_height: if ui.ctx().content_rect().height() < LOW {
            TEXT_HEIGHT_LOW
        } else {
            TEXT_HEIGHT
        },
        list_below: true,
    };
    let shown = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let refused = draft.errors.field("content");
            draft
                .text
                .show(ui, app.images, &look, me, &named.offered, "", refused)
        })
        .inner;
    if shown.edited {
        draft.errors.clear_field("content");
    }
    shown
}

/// "Emoji einfügen" and "Datei anhängen", and at the end how long the text
/// is, once it nears its limit.
fn tools(
    ui: &mut Ui,
    ctx: &egui::Context,
    draft: &mut Draft,
    attaches: bool,
    needs_file: bool,
    length: usize,
) {
    let c = Theme::of(ui.ctx()).c;
    let size = vec2(ui.available_width(), control::SM);
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    // The signs line up with the text.
    let place = |n: usize| {
        let left = row.left() - 8.0 + n as f32 * (control::SM + space::S1);
        Rect::from_min_size(pos2(left, row.top()), Vec2::splat(control::SM))
    };
    let label = chat::composer_insert_emoji();
    let button = IconButton::new(Icon::Smile, label).at(place(0));
    if ui.add(button).clicked() {
        draft.picker = Some(PickerState::default());
    }
    if attaches {
        let label = chat::composer_attach_file();
        let button = IconButton::new(Icon::Paperclip, label).at(place(1));
        if ui.add(button).clicked() && draft.files.chosen.is_none() {
            draft.files.chosen = Some(pick_many(ctx, label));
        }
    }
    if needs_file && draft.errors.field("content").is_none() {
        let left = place(2).left() + space::S1;
        let words = texts::new_file_hint();
        let block = text::line(ui, words, text::META, c.muted, row.right() - left);
        let at = Rect::from_min_size(
            pos2(left, row.center().y - block.height() / 2.0),
            block.size(),
        );
        block.paint(ui.painter(), at.min);
        let id = Id::unique("new-post-file-hint");
        announce(
            &ui.interact(at, id, egui::Sense::hover()),
            egui::Role::Label,
            words,
        );
    }
    if length >= COUNT_FROM {
        let max = CONTENT_MAX as usize;
        let count = server_settings::directory_description_count(length, max);
        let color = if length > max { c.danger } else { c.muted };
        let block = Block::single(ui, &count, text::META, color);
        let at = pos2(
            row.right() - block.width(),
            row.center().y - block.height() / 2.0,
        );
        block.paint(ui.painter(), at);
    }
}

fn tags(ui: &mut Ui, draft: &mut Draft, forum: &Channel) {
    let c = Theme::of(ui.ctx()).c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S1_5;
        let chosen = chips::toggles(ui, texts::tags_label(), &forum.tags, &draft.tags);
        if let Some(tags) = chosen {
            draft.tags = tags;
            draft.errors.clear_field("tag_ids");
        }
        let refused = draft.errors.field("tag_ids");
        if refused.is_some() || needs_tag(forum) {
            let words = refused.unwrap_or(texts::new_tags_required());
            let (color, role) = match refused {
                Some(_) => (c.danger, egui::Role::Alert),
                None => (c.muted, egui::Role::Label),
            };
            let line = text::label(ui, words, text::META, color);
            announce(&line, role, words);
        }
    });
}

/// The emoji picker over the dialog; with Shift it stays open.
fn pick_emoji(ctx: &egui::Context, draft: &mut Draft, own: OwnEmoji, me: Uuid) {
    let Some(state) = &mut draft.picker else {
        return;
    };
    let title = chat::composer_insert_emoji();
    match emoji::show(ctx, "new-post-emoji", title, me, own, &[], state) {
        Some(PickerEvent::Picked { emoji, keep_open }) => {
            emoji_usage::record(ctx, me, &emoji, emoji_usage::Use::Insert);
            draft.text.insert(&emoji);
            draft.errors.clear_field("content");
            if !keep_open {
                draft.picker = None;
            }
        }
        Some(PickerEvent::Closed) => draft.picker = None,
        None => {}
    }
}
