//! "Profil": the account's card is the form. A click on its picture, its
//! banner or one of its texts changes just that (face.rs); under it the
//! username and, folded away, what the card looks like (look.rs). All of
//! it, the pictures too, counts with "Speichern" in the page's bar.

mod face;
mod form;
mod look;
mod pictures;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;

use egui::{Rect, Ui, vec2};
use gelabber_client::{ApiError, ProfilePatch, SET_SERVER_TAG, User};
use gelabber_i18n::{auth, settings as texts};
use uuid::Uuid;

pub(super) use self::look::tag_choices;

use self::form::Form;
use self::pictures::{Picture, Pictures};
use super::bio::BioState;
use super::controls::{self, Named};
use super::{adopt_user, me, op_pending, settled};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::server_settings::lead_to;
use crate::theme::{motion, space};
use crate::username;
use crate::widgets::{StatusTone, TextField};

/// The fields from top to bottom: a refused save leads to the first of them.
const ORDER: [&str; 5] = ["name", "pronouns", "status_text", "bio", "username"];

/// One request of a save. They run one after the other: each answers with
/// the whole account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Avatar,
    Banner,
    Profile,
    Tag,
}

impl Write {
    /// The client's operation it runs as.
    fn op(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Banner => "banner",
            Self::Profile => "profile",
            Self::Tag => SET_SERVER_TAG,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    form: Option<Form>,
    /// The saved account as the form last showed it ([`Form::follow`]).
    loaded: Option<Form>,
    pictures: Pictures,
    /// Whose tag shows after the name, as chosen; `None` follows the account.
    tag: Option<Option<Uuid>>,
    dirty: bool,
    errors: FormErrors,
    /// What is left of a save, the running request first.
    writes: VecDeque<Write>,
    /// The first of `writes` is on its way.
    running: bool,
    /// The form as the running request sent it.
    sent: Option<Form>,
    /// The tags of the account's servers were read on this visit: one was
    /// perhaps left meanwhile.
    tags_read: bool,
    /// The own profile was asked for, for the operator's badge.
    profile_read: bool,
    bio: BioState,
    look: look::State,
    /// When an effect or a frame was chosen: it runs once on the card.
    played: Option<f64>,
    /// When the changes were discarded: the card fades back.
    faded: Option<f64>,
}

impl State {
    /// Something here is not saved.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn saving(&self) -> bool {
        !self.writes.is_empty()
    }

    /// Why the last save was refused, where no field says it.
    pub fn refusal(&self) -> Option<&str> {
        self.errors.form.as_deref()
    }

    pub fn discard(&mut self, ctx: &egui::Context, user: &User) {
        self.form = Some(Form::of(user));
        self.pictures.discard();
        self.tag = None;
        self.errors = FormErrors::default();
        self.dirty = false;
        self.faded = Some(ctx.input(|i| i.time));
        ctx.request_repaint();
    }

    pub fn save(&mut self, ctx: &egui::Context, app: &mut AppCtx) {
        let (Some(user), Some(form)) = (me(app), &self.form) else {
            return;
        };
        if self.saving() || !self.dirty {
            return;
        }
        let refused = form.validate();
        if !refused.is_empty() {
            self.errors.set_fields(refused);
            ctx.request_repaint();
            return;
        }
        self.errors = FormErrors::default();
        self.writes = self.changes(app, &user).into();
        self.step(app);
        ctx.request_repaint();
    }

    /// What of the page differs from the account.
    fn changes(&self, app: &AppCtx, user: &User) -> Vec<Write> {
        let worn = app
            .client
            .with_state(|s| s.server_tags.as_ref().and_then(|tags| tags.server_id));
        let profile = self
            .form
            .as_ref()
            .is_some_and(|form| self.patch(form, user) != ProfilePatch::default());
        [
            (Write::Avatar, self.pictures.avatar.uploads()),
            (Write::Banner, self.pictures.banner.uploads()),
            (Write::Profile, profile),
            (Write::Tag, self.tag.is_some_and(|tag| tag != worn)),
        ]
        .into_iter()
        .filter_map(|(write, changed)| changed.then_some(write))
        .collect()
    }

    fn patch(&self, form: &Form, user: &User) -> ProfilePatch {
        let differs = |picture: &Picture, saved: &Option<String>| {
            picture
                .address()
                .filter(|address| Some(*address) != saved.as_deref().or(Some("")))
                .map(str::to_owned)
        };
        ProfilePatch {
            avatar_url: differs(&self.pictures.avatar, &user.avatar_url),
            banner_url: differs(&self.pictures.banner, &user.banner_url),
            ..form.patch(user)
        }
    }

    /// Sends the next request of the save, and takes the answer of the one
    /// that ran. Another view may change the account at the same time (the
    /// status in the account's menu): this one waits for it.
    fn step(&mut self, app: &mut AppCtx) {
        let Some(&write) = self.writes.front() else {
            return;
        };
        if self.running {
            let Some(result) = settled(app, write.op()) else {
                return;
            };
            self.running = false;
            match result {
                Ok(()) => {
                    self.writes.pop_front();
                    self.saved(app, write);
                }
                Err(error) => {
                    self.writes.clear();
                    self.refused(app, write, &error);
                }
            }
        }
        if let Some(&write) = self.writes.front()
            && !op_pending(app, write.op())
        {
            self.send(app, write);
        }
    }

    fn send(&mut self, app: &mut AppCtx, write: Write) {
        let (Some(user), Some(form)) = (me(app), self.form.clone()) else {
            self.writes.clear();
            return;
        };
        self.running = true;
        match write {
            Write::Avatar => self.pictures.avatar.send_avatar(app),
            Write::Banner => self.pictures.banner.send_banner(app),
            Write::Profile => {
                app.client.update_profile(self.patch(&form, &user));
                self.sent = Some(form);
            }
            Write::Tag => app.client.set_server_tag(self.tag.flatten()),
        }
    }

    fn saved(&mut self, app: &mut AppCtx, write: Write) {
        match write {
            Write::Avatar => self.pictures.avatar = Picture::Saved,
            Write::Banner => self.pictures.banner = Picture::Saved,
            Write::Profile => {
                for picture in [&mut self.pictures.avatar, &mut self.pictures.banner] {
                    if picture.address().is_some() {
                        *picture = Picture::Saved;
                    }
                }
            }
            Write::Tag => {
                self.tag = None;
                return;
            }
        }
        let Some(user) = app.client.with_state(|s| s.me().cloned()) else {
            return;
        };
        adopt_user(app, &user);
        // What was typed since stays, unsaved.
        if write == Write::Profile
            && let (Some(form), Some(sent)) = (&mut self.form, self.sent.take())
        {
            let now = Form::of(&user);
            form.follow(&sent, &now);
            self.loaded = Some(now);
        }
    }

    fn refused(&mut self, app: &mut AppCtx, write: Write, error: &ApiError) {
        self.errors.from_failure(&Failure::from_api(error), &ORDER);
        if write == Write::Avatar {
            // One removed on another device meanwhile.
            app.client.load_recent_avatars();
        }
        if write == Write::Tag {
            self.errors.form = Some(texts::card_tag_failed().to_owned());
        }
    }

    /// The answers and the files of this frame, before the page draws.
    fn follow(&mut self, ui: &mut Ui, app: &mut AppCtx) {
        self.step(app);
        if !std::mem::replace(&mut self.tags_read, true) {
            app.client.load_server_tags();
        }
        // Whether an operator shows their badge only their profile says.
        if app.session.operator()
            && let Some(user) = me(app)
            && !std::mem::replace(&mut self.profile_read, true)
        {
            app.client.load_profile(user.id, None);
        }
        let busy = self.saving();
        self.pictures.follow(ui, busy);
    }

    /// How much of the card is there: it fades back after "Verwerfen".
    fn shown(&mut self, ui: &Ui) -> f32 {
        let Some(since) = self.faded else { return 1.0 };
        let seconds = motion::time(ui.ctx(), motion::SMALL);
        let age = ui.input(|i| i.time - since) as f32;
        if age >= seconds {
            self.faded = None;
            return 1.0;
        }
        ui.ctx().request_repaint();
        age / seconds
    }
}

pub(super) fn page(ui: &mut Ui, app: &mut AppCtx, user: &User, s: &mut State) {
    s.follow(ui, app);
    let user = me(app).unwrap_or_else(|| user.clone());
    let saved = Form::of(&user);
    let mut form = s.form.take().unwrap_or_else(|| saved.clone());
    if let Some(loaded) = &s.loaded {
        form.follow(loaded, &saved);
    }
    s.loaded = Some(saved);
    let mut submitted = face::show(ui, app, &user, s, &mut form);
    s.pictures.failure(ui);
    ui.add_space(space::S6);
    submitted |= username_row(ui, &mut form.username, &mut s.errors);
    controls::fold(ui, "look", texts::card_look(), |ui| {
        look::show(ui, app, &user, s, &mut form);
    });
    s.form = Some(form);
    s.dirty = !s.changes(app, &user).is_empty();
    if submitted {
        s.save(&ui.ctx().clone(), app);
    }
}

/// "Benutzername", which is not on the card as a text of its own; true once
/// Enter asks to save it.
fn username_row(ui: &mut Ui, value: &mut String, errors: &mut FormErrors) -> bool {
    let label = auth::field_label_username();
    let error = errors.field("username").map(str::to_owned);
    let named = Named::new(label).hint(texts::profile_username_hint());
    let field = controls::setting_row(ui, named, vec2(controls::SELECT, 37.0), |ui| {
        TextField::new("username", value)
            .name(label)
            // And an "@" typed before it.
            .char_limit(username::USERNAME_MAX + 1)
            .invalid(error.is_some())
            .show(ui)
    });
    lead_to(errors, &["username"], &field.response);
    if field.response.changed() {
        errors.clear_field("username");
    }
    if let Some(error) = error {
        let id = field.response.id;
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(error.as_str()));
        controls::note(ui, &error, StatusTone::Error);
    }
    field.submitted
}

/// The row an address leads to: `rect` of the card, called `title`.
fn part(ui: &Ui, rect: Rect, title: &str) {
    super::section::row(ui, rect, title);
}
