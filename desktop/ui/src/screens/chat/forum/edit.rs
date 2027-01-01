//! The dialogs that change a post's title or its tags (web
//! forums/PostDialogs.tsx). They close once it is saved.

use egui::Ui;
use gelabber_client::{ApiError, ChannelKind, OpState, POST_TITLE_MAX, PostCard, PostPatch};
use gelabber_i18n::{common, forums as texts};
use uuid::Uuid;

use super::chips;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::auth::form_error;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField, announce, filled};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Title,
    Tags,
}

pub struct Edit {
    pub server: Uuid,
    post: Uuid,
    part: Part,
    title: String,
    tags: Vec<Uuid>,
    errors: FormErrors,
    sent: bool,
}

impl Edit {
    pub fn new(post: &PostCard, part: Part) -> Self {
        Self {
            server: post.server_id,
            post: post.id,
            part,
            title: post.title.clone(),
            tags: post.tag_ids.clone(),
            errors: FormErrors::default(),
            sent: false,
        }
    }

    /// Takes the answer; false once the change is saved.
    fn answered(&mut self, app: &AppCtx) -> bool {
        if !self.sent {
            return true;
        }
        let op = format!("post_edit:{}", self.post);
        match app.client.with_state(|s| s.op(&op).cloned()) {
            Some(OpState::Done) => {
                app.client.clear_op(op);
                false
            }
            Some(OpState::Failed(error)) => {
                app.client.clear_op(op);
                self.sent = false;
                refresh_tags(app, self.server, &error);
                self.errors
                    .from_failure(&Failure::from_api(&error), &["title", "tag_ids"]);
                true
            }
            _ => true,
        }
    }

    fn send(&mut self, app: &AppCtx, patch: PostPatch) {
        self.errors = FormErrors::default();
        self.sent = true;
        app.client.update_post(self.post, patch);
    }
}

/// Reads the server again when it refused a post for a tag that is gone: the
/// dialogs leave out what is not among the forum's, so the next try goes
/// through.
pub(super) fn refresh_tags(app: &AppCtx, server: Uuid, error: &ApiError) {
    if Failure::from_api(error).fields.contains_key("tag_ids") {
        app.client.refresh_server(server);
    }
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &AppCtx, edit: &mut Edit) -> bool {
    if !edit.answered(app) {
        return false;
    }
    let Some((card, forum)) = app.client.with_state(|s| {
        let card = s.posts.get(&edit.post)?.clone();
        let forum = s.forum(card.forum_id)?.clone();
        Some((card, forum))
    }) else {
        return false;
    };
    // A tag deleted meanwhile cannot be kept.
    edit.tags
        .retain(|id| forum.tags.iter().any(|tag| tag.id == *id));
    let title = match edit.part {
        Part::Title => texts::post_edit_title(),
        Part::Tags => texts::post_edit_tags(),
    };
    // A media channel's post may go without a title.
    let optional = forum.kind == ChannelKind::Media;
    let dirty = edit.part == Part::Title && edit.title != card.title;
    let mut done = false;
    let output = Modal::new("post-edit", title).dirty(dirty).show(
        ui.ctx(),
        |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            let mut submit = false;
            match edit.part {
                Part::Title => {
                    let field = TextField::new("post-title", &mut edit.title)
                        .label(if optional {
                            texts::new_title_optional()
                        } else {
                            texts::new_title_label()
                        })
                        .autofocus(true)
                        .char_limit(POST_TITLE_MAX)
                        .error(edit.errors.field("title"))
                        .show(ui);
                    submit = field.submitted;
                    if field.response.changed() {
                        edit.errors.clear_field("title");
                    }
                }
                Part::Tags => {
                    let chosen = chips::toggles(ui, texts::tags_label(), &forum.tags, &edit.tags);
                    if let Some(tags) = chosen {
                        edit.tags = tags;
                        edit.errors.clear_field("tag_ids");
                    }
                    if let Some(error) = edit.errors.field("tag_ids") {
                        let color = Theme::of(ui.ctx()).c.danger;
                        let line = text::label(ui, error, text::META, color);
                        announce(&line, egui::Role::Alert, error);
                    }
                }
            }
            form_error(ui, &edit.errors);
            crate::widgets::modal::footer(ui, |ui| {
                let there = match edit.part {
                    Part::Title => optional || filled(&[&edit.title]),
                    Part::Tags => !forum.require_tag || !edit.tags.is_empty(),
                };
                let button = Button::new(common::save())
                    .primary()
                    .needs(there)
                    .pending(edit.sent.then_some(texts::post_saving()));
                submit |= ui.add(button).clicked();
                done = ui.add(Button::new(common::cancel()).ghost()).clicked();
            });
            if !submit || edit.sent {
                return;
            }
            match edit.part {
                Part::Title => {
                    let title = edit.title.trim();
                    if title.is_empty() && !optional {
                        let error = field_message("title", "required");
                        edit.errors.set_fields(vec![("title", error)]);
                    } else if title == card.title {
                        done = true;
                    } else {
                        let title = Some(title.to_owned());
                        edit.send(
                            app,
                            PostPatch {
                                title,
                                ..PostPatch::default()
                            },
                        );
                    }
                }
                Part::Tags if forum.require_tag && edit.tags.is_empty() => {
                    let error = texts::new_tags_required().to_owned();
                    edit.errors.set_fields(vec![("tag_ids", error)]);
                }
                Part::Tags => {
                    let tag_ids = Some(edit.tags.clone());
                    edit.send(
                        app,
                        PostPatch {
                            tag_ids,
                            ..PostPatch::default()
                        },
                    );
                }
            }
        },
        None,
    );
    !(output.close_requested || done)
}
