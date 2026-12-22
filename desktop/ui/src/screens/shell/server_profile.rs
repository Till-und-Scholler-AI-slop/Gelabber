//! "Serverprofil bearbeiten" (GEL-91, GEL-94, web ServerProfileDialog.tsx):
//! what the user shows in one server in place of their account's values: a
//! picture, a banner, a nickname, "Über mich" and pronouns. What is not set
//! shows the account's, and "Kontowert verwenden" goes back to it. As in
//! the account's profile (settings/card.rs) a picture saves at once and the
//! texts wait for "Speichern". Every member may set it; in a timeout the
//! server refuses, and the dialog says so.

use egui::{Color32, Sense, Ui, vec2};
use gelabber_client::{
    OpState, SERVER_NICKNAME_MAX, ServerPicture, ServerProfile, ServerProfilePatch, User,
    profile_op,
};
use gelabber_i18n::{common, servers as texts, settings as settings_texts};
use uuid::Uuid;

use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::images::{ImageState, Images};
use crate::rules::{self, Failure, FormErrors, field_message};
use crate::screens::auth::{focus_invalid, form_error};
use crate::screens::settings::bio::{BioField, BioState};
use crate::screens::settings::card::{PRONOUNS_MAX, bio_max, validate_text};
use crate::screens::settings::controls::{self, ImageEvent, ImageFlow};
use crate::screens::settings::profile::is_uploaded_banner;
use crate::screens::settings::settled;
use crate::text;
use crate::theme::{Theme, control, corner};
use crate::widgets::crop::CropTarget;
use crate::widgets::field::layout_unit;
use crate::widgets::{
    Avatar, AvatarSize, Button, InlineStatus, Modal, StatusTone, TextField, load_error,
};

/// The dialog's texts, top to bottom.
const ORDER: [&str; 3] = ["nickname", "bio", "pronouns"];

/// The write under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Texts,
    Upload(ServerPicture),
    Remove(ServerPicture),
}

pub struct Edit {
    pub server: Uuid,
    requested: bool,
    /// The texts typed here; the rest shows as saved.
    typed: ServerProfilePatch,
    bio: BioState,
    /// The picked image on its way through the crop dialog.
    image: Option<(ServerPicture, ImageFlow)>,
    running: Option<Write>,
    /// The picture just saved: "Gespeichert." beside its buttons.
    saved: Option<ServerPicture>,
    errors: FormErrors,
}

impl Edit {
    fn new(server: Uuid) -> Self {
        Self {
            server,
            requested: false,
            typed: ServerProfilePatch::default(),
            bio: BioState::default(),
            image: None,
            running: None,
            saved: None,
            errors: FormErrors::default(),
        }
    }

    /// Sends the texts that changed, unless one is refused already; true
    /// when there is nothing to save.
    fn save(&mut self, app: &AppCtx, profile: &ServerProfile) -> bool {
        let patch = changes(&self.typed, profile);
        let max = bio_max(app.client.http().server_version().as_deref());
        let refused = refusals(&patch, max);
        if !refused.is_empty() {
            self.errors.set_fields(refused);
            return false;
        }
        if patch == ServerProfilePatch::default() {
            return true;
        }
        app.client.set_server_texts(self.server, patch);
        self.running = Some(Write::Texts);
        false
    }

    /// Why the picture was not kept, under its buttons; the focus stays.
    fn refuse(&mut self, picture: ServerPicture, why: String) {
        self.errors.set_fields(vec![(picture.name(), why)]);
        self.errors.focus = None;
    }
}

/// Opens the dialog on what the account shows in `server`.
pub fn open(ctx: &egui::Context, server: Uuid) {
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::ServerProfile(Box::new(Edit::new(server))));
    });
}

fn target(picture: ServerPicture) -> CropTarget {
    match picture {
        ServerPicture::Avatar => CropTarget::AVATAR,
        ServerPicture::Banner => CropTarget::BANNER,
    }
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &AppCtx, edit: &mut Edit) -> bool {
    let ctx = ui.ctx().clone();
    let server = edit.server;
    let Some(me) = app.client.with_state(|s| s.me().cloned()) else {
        return false;
    };
    if !edit.requested {
        edit.requested = true;
        app.client.load_profile(me.id, Some(server));
    }
    if let Some(write) = edit.running
        && !edit
            .image
            .as_ref()
            .is_some_and(|(_, flow)| flow.preparing())
        && let Some(result) = settled(app, &format!("server_profile:{server}"))
    {
        edit.running = None;
        match (write, result) {
            (Write::Texts, Ok(())) => return false,
            (Write::Texts, Err(e)) => {
                edit.errors.from_failure(&Failure::from_api(&e), &ORDER);
            }
            (Write::Upload(picture) | Write::Remove(picture), Ok(())) => {
                edit.saved = Some(picture);
            }
            (Write::Upload(picture) | Write::Remove(picture), Err(e)) => {
                let why = rules::failure_message(&Failure::from_api(&e), chrono::Utc::now());
                edit.refuse(picture, why);
            }
        }
    }
    // Esc in the crop dialog or the emoji picker over this one is theirs.
    let covered = edit.image.is_some() || edit.bio.picking();
    let (profile, loading) = app.client.with_state(|s| {
        let card = s.profiles.get(&(me.id, Some(server)));
        (
            card.and_then(|card| card.server_profile.clone()),
            matches!(
                s.op(&profile_op(me.id, Some(server))),
                None | Some(OpState::Pending)
            ),
        )
    });
    let busy = edit.running.is_some();
    let saving = edit.running == Some(Write::Texts);
    let (mut submit, mut save, mut done) = (false, false, false);
    let mut buttons = |ui: &mut Ui| {
        let button = Button::new(common::save())
            .primary()
            .disabled(busy && !saving)
            .pending(saving.then_some(texts::server_profile_saving()));
        save = ui.add(button).clicked();
        done = ui.add(Button::new(common::cancel()).ghost()).clicked();
    };
    let footer: Option<&mut dyn FnMut(&mut Ui)> = match profile {
        Some(_) => Some(&mut buttons),
        None => None,
    };
    let output = Modal::new(
        ("server-profile-dialog", server),
        texts::server_profile_title(),
    )
    .show(
        &ctx,
        |ui| {
            let Some(profile) = &profile else {
                if loading {
                    let muted = Theme::of(ui.ctx()).c.muted;
                    text::label(ui, common::loading(), text::BODY, muted);
                } else if load_error(ui, texts::server_profile_load_failed(), false) {
                    app.client.load_profile(me.id, Some(server));
                }
                return;
            };
            submit = form(ui, app, edit, &me, profile);
        },
        footer,
    );
    if let Some(profile) = &profile
        && (submit || save)
        && !busy
    {
        done |= edit.save(app, profile);
    }
    if let Some((picture, flow)) = edit.image.take() {
        let (next, event) = flow.step(&ctx);
        edit.image = next.map(|flow| (picture, flow));
        match event {
            None => {}
            Some(ImageEvent::Applied) => edit.running = Some(Write::Upload(picture)),
            Some(ImageEvent::Ready(data, kind)) => {
                app.client
                    .upload_server_picture(server, picture, kind, data);
            }
            Some(ImageEvent::Failed(message)) => {
                edit.running = None;
                edit.refuse(picture, message);
            }
        }
    }
    !(done || (output.close_requested && !covered))
}

/// The pictures and the texts; true when Enter in one saves.
fn form(ui: &mut Ui, app: &AppCtx, edit: &mut Edit, me: &User, profile: &ServerProfile) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let busy = edit.running.is_some();
    ui.spacing_mut().item_spacing.y = 0.0;
    controls::paragraph(ui, texts::server_profile_hint(), text::META, c.muted, width);
    ui.add_space(20.0);
    picture_field(ui, app, edit, ServerPicture::Avatar, me, profile);
    ui.add_space(20.0);
    picture_field(ui, app, edit, ServerPicture::Banner, me, profile);
    ui.add_space(20.0);

    let mut submit = false;
    let mut nickname = shown(&edit.typed.nickname, &profile.nickname);
    let field = TextField::new("nickname", &mut nickname)
        .label(texts::server_profile_label())
        .placeholder(&me.name)
        .error(edit.errors.field("nickname"))
        .char_limit(SERVER_NICKNAME_MAX)
        .show(ui);
    submit |= field.submitted;
    let label = texts::server_profile_label();
    let reset = account_value(ui, label, &mut nickname, busy);
    if field.response.changed() || reset {
        edit.typed.nickname = Some(nickname);
        edit.errors.clear_field("nickname");
    }
    ui.add_space(20.0);

    let mut bio = shown(&edit.typed.bio, &profile.bio);
    let changed = BioField {
        id: "bio",
        user: me.id,
        placeholder: me.bio.as_deref(),
        max: bio_max(app.client.http().server_version().as_deref()),
        error: edit.errors.field("bio"),
    }
    .show(ui, app.images, &mut edit.bio, &mut bio);
    let reset = account_value(ui, settings_texts::card_bio(), &mut bio, busy);
    if changed || reset {
        edit.typed.bio = Some(bio);
        edit.errors.clear_field("bio");
    }
    ui.add_space(20.0);

    let mut pronouns = shown(&edit.typed.pronouns, &profile.pronouns);
    let label = settings_texts::card_pronouns();
    let field = TextField::new("pronouns", &mut pronouns)
        .label(label)
        .placeholder(
            me.pronouns
                .as_deref()
                .unwrap_or(settings_texts::card_pronouns_placeholder()),
        )
        .error(edit.errors.field("pronouns"))
        .char_limit(PRONOUNS_MAX)
        .show(ui);
    submit |= field.submitted;
    let reset = account_value(ui, label, &mut pronouns, busy);
    if field.response.changed() || reset {
        edit.typed.pronouns = Some(pronouns);
        edit.errors.clear_field("pronouns");
    }
    ui.add_space(20.0);

    form_error(ui, &edit.errors);
    // Which reads it out; the field scrolls into view with it.
    focus_invalid(ui, &mut edit.errors);
    submit
}

/// A text as its field shows it: as typed, else as saved.
fn shown(typed: &Option<String>, saved: &Option<String>) -> String {
    typed
        .as_ref()
        .or(saved.as_ref())
        .cloned()
        .unwrap_or_default()
}

/// The typed texts that differ from the saved ones, trimmed; an empty one
/// is the account's value again.
fn changes(typed: &ServerProfilePatch, saved: &ServerProfile) -> ServerProfilePatch {
    let differ = |typed: &Option<String>, saved: &Option<String>| {
        let value = typed.as_ref()?.replace("\r\n", "\n").trim().to_owned();
        (value != saved.as_deref().unwrap_or_default()).then_some(value)
    };
    ServerProfilePatch {
        nickname: differ(&typed.nickname, &saved.nickname),
        bio: differ(&typed.bio, &saved.bio),
        pronouns: differ(&typed.pronouns, &saved.pronouns),
    }
}

/// Why the server would refuse a text, at its field.
fn refusals(patch: &ServerProfilePatch, bio_max: usize) -> Vec<(&'static str, String)> {
    let text = |value: &Option<String>, max, lines| validate_text(value.as_deref()?, max, lines);
    let nickname = patch.nickname.as_deref().filter(|name| !name.is_empty());
    [
        ("nickname", nickname.and_then(rules::validate_name)),
        ("bio", text(&patch.bio, bio_max, true)),
        ("pronouns", text(&patch.pronouns, PRONOUNS_MAX, false)),
    ]
    .into_iter()
    .filter_map(|(field, code)| Some((field, field_message(field, code?))))
    .collect()
}

/// "Kontowert verwenden" under a text, which it empties; off while the
/// account's value shows already. True when it did.
fn account_value(ui: &mut Ui, field: &str, text: &mut String, busy: bool) -> bool {
    ui.add_space(4.0);
    let clicked = ui
        .add(use_account(
            &texts::server_profile_use_account_for(field),
            text.trim().is_empty() || busy,
        ))
        .clicked();
    if clicked {
        text.clear();
    }
    clicked
}

/// `name`: with the field's name, for screen readers, as every field has
/// the button.
fn use_account(name: &str, disabled: bool) -> Button<'_> {
    Button::new(texts::server_profile_use_account())
        .name(name)
        .small()
        .ghost()
        .disabled(disabled)
}

/// One picture: what shows now, the upload with its crop dialog, and the
/// way back to the account's. A still: an animated file gives its first
/// frame.
fn picture_field(
    ui: &mut Ui,
    app: &AppCtx,
    edit: &mut Edit,
    picture: ServerPicture,
    me: &User,
    profile: &ServerProfile,
) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let (label, upload, pick, own) = match picture {
        ServerPicture::Avatar => (
            settings_texts::profile_picture(),
            settings_texts::profile_upload(),
            settings_texts::profile_pick_label(),
            profile.avatar_url.as_deref(),
        ),
        ServerPicture::Banner => (
            settings_texts::card_banner(),
            settings_texts::card_banner_upload(),
            settings_texts::card_banner_pick_label(),
            profile.banner_url.as_deref(),
        ),
    };
    controls::paint(ui, ui.cursor().min, label, text::UI, c.text);
    ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
    if picture == ServerPicture::Banner
        && let Some(url) = own.or(me.banner_url.as_deref())
    {
        banner(ui, app.images, url);
        ui.add_space(8.0);
    }
    let height = match picture {
        ServerPicture::Avatar => AvatarSize::Lg.px(),
        ServerPicture::Banner => control::SM,
    };
    let busy = edit.running.is_some();
    controls::row(ui, 12.0, height, |ui| {
        if picture == ServerPicture::Avatar {
            ui.add(
                Avatar::new(Some(me.id), &me.name)
                    .image(own.or(me.avatar_url.as_deref()), app.images)
                    .size(AvatarSize::Lg),
            );
        }
        let uploading = edit.running == Some(Write::Upload(picture));
        let button = Button::new(upload)
            .small()
            .disabled(busy && !uploading)
            .pending(uploading.then_some(settings_texts::profile_uploading()));
        if ui.add(button).clicked() && !busy && edit.image.is_none() {
            edit.saved = None;
            edit.errors.clear_field(picture.name());
            edit.image = Some((picture, ImageFlow::pick(ui.ctx(), pick, target(picture))));
        }
        let name = texts::server_profile_use_account_for(label);
        if ui.add(use_account(&name, own.is_none() || busy)).clicked() {
            edit.saved = None;
            edit.errors.clear_field(picture.name());
            app.client.remove_server_picture(edit.server, picture);
            edit.running = Some(Write::Remove(picture));
        }
        if edit.saved == Some(picture) {
            ui.add(InlineStatus::new(
                Some(texts::server_profile_saved()),
                StatusTone::Success,
            ));
        }
    });
    if let Some(e) = edit.errors.field(picture.name()) {
        ui.add_space(6.0);
        controls::paragraph(ui, e, text::META, c.danger, width);
    }
}

/// The banner over the whole width at 3:1.
fn banner(ui: &mut Ui, images: &Images, url: &str) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, width / 3.0), Sense::hover());
    let round = corner(theme.radius.md);
    let texture = match images.get(ui.ctx(), url) {
        ImageState::Ready(texture) if is_uploaded_banner(url) => texture,
        _ => {
            ui.painter().rect_filled(rect, round, theme.c.surface);
            return;
        }
    };
    let uv = crate::images::cover_uv(texture.resolution_vec2(), rect.size());
    ui.painter().add(
        egui::epaint::RectShape::filled(rect, round, Color32::WHITE).with_texture(texture.id(), uv),
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use super::*;
    use crate::app::testkit::{
        FakeApi, HOME, LENA, Reply, click, click_role, content_type, focused_label, launcher, lena,
        query, raw_body, wait_for, wait_for_label, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    const ENTRY: &str = "Serverprofil bearbeiten";
    const PICTURE: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";

    /// Lena's session on a server of `version`.
    fn session(version: &str) -> Reply {
        Reply::json(json!({
            "user": lena(), "csrf_token": "csrf", "operator": false,
            "server_version": version
        }))
    }

    /// The writes the server took: `METHOD …/members/me…` and the body.
    type Writes = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    /// Wohnzimmer, which keeps Lena's profile there, `kept` at first.
    /// `refuse` answers a write in place of keeping it.
    fn server(
        kept: Value,
        refuse: impl Fn(&str) -> Option<Reply> + Send + Sync + 'static,
    ) -> (FakeApi, Writes) {
        let writes = Writes::default();
        let log = writes.clone();
        let kept = Mutex::new(kept);
        let api = FakeApi::start(true, move |method, path, body| {
            let own = format!("/servers/{HOME}/members/me");
            if (method, path) == ("GET", &*format!("/users/{LENA}")) {
                let mut card = lena();
                card["deactivated"] = false.into();
                card["can_message"] = false.into();
                card["can_friend"] = false.into();
                if query() == format!("server={HOME}") {
                    card["server_profile"] = kept.lock().clone();
                }
                return Some(Reply::json(card));
            }
            let Some(part) = path.strip_prefix(&own) else {
                return workspace(method, path);
            };
            log.lock().push((format!("{method} me{part}"), raw_body()));
            if let Some(refused) = refuse(body) {
                return Some(refused);
            }
            let mut kept = kept.lock();
            let blank_is_none = |text: &Value| match text.as_str() {
                Some("") => Value::Null,
                _ => text.clone(),
            };
            match (method, part) {
                ("PATCH", "") => {
                    let sent: Value = serde_json::from_str(body).unwrap();
                    for (field, text) in sent.as_object().unwrap() {
                        kept[field] = blank_is_none(text);
                    }
                }
                ("PUT", _) => {
                    assert!(["image/jpeg", "image/png"].contains(&&*content_type()));
                    let part = part.trim_start_matches('/');
                    kept[format!("{part}_url")] =
                        format!("/api/server-{part}s/{HOME}/{LENA}/{PICTURE}").into();
                }
                _ => kept[format!("{}_url", part.trim_start_matches('/'))] = Value::Null,
            }
            Some(Reply::json(kept.clone()))
        });
        (api, writes)
    }

    fn profile(fields: Value) -> Value {
        let mut profile = json!({"nickname": null, "avatar_url": null, "banner_url": null,
            "bio": null, "pronouns": null});
        for (field, value) in fields.as_object().unwrap() {
            profile[field] = value.clone();
        }
        profile
    }

    /// The server's menu, opened from its name.
    fn menu(h: &mut Harness<'_, Launcher>) {
        wait_for_label(h, "allgemein");
        click_role(h, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(h, "Servereinstellungen");
    }

    fn field(h: &Harness<'_, Launcher>, label: &str) -> Option<String> {
        use egui_kittest::kittest::NodeT;
        let inputs = [Role::TextInput, Role::MultilineTextInput];
        let node = inputs
            .into_iter()
            .find_map(|role| h.query_by_role_and_label(role, label))?;
        Some(node.accesskit_node().value().unwrap_or_default())
    }

    /// The dialog, open with the profile in it.
    fn opened(api: &FakeApi) -> Harness<'static, Launcher> {
        let mut h = launcher(api, &format!("/s/{HOME}"));
        menu(&mut h);
        click(&mut h, ENTRY);
        wait_for(&mut h, "the dialog's fields", |h| {
            field(h, "Spitzname").is_some()
        });
        wait_until_idle(&mut h);
        h
    }

    fn type_into(h: &mut Harness<'_, Launcher>, label: &str, role: Role, text: &str) {
        h.get_by_role_and_label(role, label).focus();
        h.run_steps(2);
        h.get_by_role_and_label(role, label).type_text(text);
        h.run_steps(2);
    }

    /// Whether the button of `name` answers; it is off without a value.
    fn enabled(h: &Harness<'_, Launcher>, name: &str) -> bool {
        use egui_kittest::kittest::NodeT;
        let node = h.get_by_role_and_label(Role::Button, name);
        !node.accesskit_node().is_disabled()
    }

    fn json_of(write: &(String, Vec<u8>)) -> Value {
        serde_json::from_slice(&write.1).unwrap()
    }

    /// Lena as the member list of Wohnzimmer has her.
    fn member(h: &mut Harness<'_, Launcher>) -> gelabber_client::Member {
        let client = h.state_mut().app().expect("the app").client().clone();
        client.with_state(|s| {
            let detail = s.detail(HOME.parse().unwrap()).unwrap();
            let of = |m: &&gelabber_client::Member| m.user_id.to_string() == LENA;
            detail.members.iter().find(of).unwrap().clone()
        })
    }

    /// A v0.28 server keeps no profile per server, so its menu does not
    /// offer one; a v0.29 server's does (remove in v0.30).
    #[test]
    fn only_a_server_that_keeps_profiles_offers_the_server_profile() {
        for (version, offered) in [("0.28.0", false), ("0.29.0", true)] {
            let _config = TempConfig::new("server-profile-version");
            let api = FakeApi::start(true, move |method, path, _| {
                if (method, path) == ("GET", "/auth/session") {
                    return Some(session(version));
                }
                workspace(method, path)
            });
            let mut h = launcher(&api, &format!("/s/{HOME}"));
            menu(&mut h);
            assert_eq!(h.query_by_label(ENTRY).is_some(), offered, "{version}");
        }
    }

    /// GEL-91, GEL-94: the texts save together and only as far as they
    /// changed, trimmed. A refusal keeps the dialog open with the reason at
    /// its field; it closes once they are kept.
    #[test]
    fn the_server_profile_saves_the_texts_that_changed() {
        let _config = TempConfig::new("server-profile-save");
        let refuse = |body: &str| {
            body.contains("(Operator)").then(|| {
                Reply::status(
                    422,
                    json!({"error": "validation_failed", "message": "validation_failed",
                           "fields": {"nickname": "reserved"}}),
                )
            })
        };
        let (api, writes) = server(profile(json!({"pronouns": "sie/ihr"})), refuse);
        let mut h = opened(&api);
        assert_eq!(field(&h, "Pronomen").as_deref(), Some("sie/ihr"));
        type_into(&mut h, "Spitzname", Role::TextInput, " Chef (Operator) ");
        type_into(&mut h, "Über mich", Role::MultilineTextInput, "Nur hier.");
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the reason, read out at the field", |h| {
            use egui_kittest::kittest::NodeT;
            let field = h.get_by_role_and_label(Role::TextInput, "Spitzname");
            let refused = texts::server_profile_reserved();
            field.accesskit_node().description().as_deref() == Some(refused)
                && focused_label(h).as_deref() == Some("Spitzname")
        });
        assert_eq!(
            json_of(&writes.lock()[0]),
            json!({"nickname": "Chef (Operator)", "bio": "Nur hier."})
        );

        click(&mut h, "Spitzname: Kontowert verwenden");
        wait_for(&mut h, "the empty field", |h| {
            field(h, "Spitzname").as_deref() == Some("")
        });
        type_into(&mut h, "Spitzname", Role::TextInput, "Chefin");
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the dialog closed", |h| {
            field(h, "Spitzname").is_none()
        });
        assert_eq!(writes.lock().len(), 2);
        assert_eq!(member(&mut h).nickname.as_deref(), Some("Chefin"));
    }

    /// "Kontowert verwenden" empties a text, which "Speichern" clears; it
    /// is off for a text that shows the account's value already. In a
    /// timeout the server refuses, and the dialog says so.
    #[test]
    fn the_account_value_clears_a_text() {
        let _config = TempConfig::new("server-profile-clear");
        let (api, writes) = server(profile(json!({"nickname": "Chefin"})), |_| {
            Some(Reply::status(
                403,
                json!({"error": "timed_out", "message": "x"}),
            ))
        });
        let mut h = opened(&api);
        assert!(!enabled(&h, "Pronomen: Kontowert verwenden"));
        assert!(!enabled(&h, "Über mich: Kontowert verwenden"));
        click(&mut h, "Spitzname: Kontowert verwenden");
        wait_for(&mut h, "the empty field", |h| {
            field(h, "Spitzname").as_deref() == Some("")
        });
        click_role(&mut h, Role::Button, "Speichern");
        wait_for_label(&mut h, gelabber_i18n::auth::error_timed_out());
        assert_eq!(json_of(&writes.lock()[0]), json!({"nickname": ""}));
        assert!(field(&h, "Spitzname").is_some());
    }

    /// GEL-94: a picture goes through the crop dialog, uploads at once at
    /// its size, and is Lena's in this server alone; "Kontowert verwenden"
    /// takes it away again.
    #[test]
    fn a_picture_saves_at_once_and_goes_back_to_the_accounts() {
        for (picture, label, size) in [
            (ServerPicture::Avatar, "Profilbild", (256, 256)),
            (ServerPicture::Banner, "Banner", (960, 320)),
        ] {
            let config = TempConfig::new("server-profile-picture");
            let (api, writes) = server(profile(json!({})), |_| None);
            let mut h = opened(&api);
            let reset = format!("{label}: Kontowert verwenden");
            assert!(!enabled(&h, &reset));
            let file = config.dir.join("wide.png");
            image::RgbaImage::from_pixel(400, 300, image::Rgba([40, 160, 40, 255]))
                .save(&file)
                .expect("png");
            let ctx = h.ctx.clone();
            state::with(&ctx, |s| {
                let Some(Dialog::ServerProfile(edit)) = &mut s.dialog else {
                    panic!("the dialog");
                };
                let file = controls::ImageFile::Path(file);
                edit.image = Some((picture, ImageFlow::open(&ctx, file, target(picture))));
            });
            wait_for_label(&mut h, "Bild zuschneiden");
            assert!(writes.lock().is_empty());
            click(&mut h, "Anwenden");
            wait_for_label(&mut h, "Gespeichert.");
            {
                let writes = writes.lock();
                let (line, body) = &writes[0];
                assert_eq!(line, &format!("PUT me/{}", picture.name()));
                let sent = image::load_from_memory(body).expect("an image");
                assert_eq!((sent.width(), sent.height()), size);
            }
            let avatar = format!("/api/server-avatars/{HOME}/{LENA}/{PICTURE}");
            let there = (picture == ServerPicture::Avatar).then_some(avatar);
            assert_eq!(member(&mut h).server_avatar_url, there);
            assert_eq!(member(&mut h).avatar_url, None);

            click(&mut h, &reset);
            // Off alone is also the write still under way.
            wait_for(&mut h, "the account's again", |h| {
                !enabled(h, &reset) && h.query_by_label("Gespeichert.").is_some()
            });
            assert_eq!(writes.lock()[1].0, format!("DELETE me/{}", picture.name()));
            assert_eq!(member(&mut h).server_avatar_url, None);
        }
    }

    /// Esc in the crop dialog closes that alone.
    #[test]
    fn esc_in_the_crop_dialog_keeps_the_server_profile_open() {
        let config = TempConfig::new("server-profile-crop-esc");
        let (api, writes) = server(profile(json!({})), |_| None);
        let mut h = opened(&api);
        let file = config.dir.join("wide.png");
        image::RgbaImage::new(400, 300).save(&file).expect("png");
        let ctx = h.ctx.clone();
        state::with(&ctx, |s| {
            let Some(Dialog::ServerProfile(edit)) = &mut s.dialog else {
                panic!("the dialog");
            };
            let flow = ImageFlow::open(&ctx, controls::ImageFile::Path(file), CropTarget::AVATAR);
            edit.image = Some((ServerPicture::Avatar, flow));
        });
        wait_for_label(&mut h, "Bild zuschneiden");
        h.key_press(egui::Key::Escape);
        wait_for(&mut h, "the crop dialog closed", |h| {
            h.query_by_label("Bild zuschneiden").is_none()
        });
        h.run_steps(2);
        assert!(field(&h, "Spitzname").is_some());
        assert!(writes.lock().is_empty());
    }
}
