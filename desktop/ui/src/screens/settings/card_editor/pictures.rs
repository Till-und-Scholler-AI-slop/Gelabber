//! The account's picture and its banner as they are to be: chosen, but not
//! sent before "Speichern".

use egui::{Rect, TextureHandle, Ui};
use gelabber_client::{RecentAvatar, User};
use gelabber_i18n::{common, settings as texts};
use uuid::Uuid;

use super::super::controls::{self, ImageEvent, ImageFlow};
use super::super::profile::{is_uploaded_banner, validate_avatar_url};
use super::super::recent_avatars::{self, Pick};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::images::{ImageState, Images};
use crate::rules::field_message;
use crate::theme::space;
use crate::widgets::crop::CropTarget;
use crate::widgets::popover::menu_item;
use crate::widgets::{Avatar, Button, Modal, Popover, TextField, modal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Which {
    Avatar,
    Banner,
}

/// What one of the two is to be.
#[derive(Default)]
pub(super) enum Picture {
    /// As the account has it.
    #[default]
    Saved,
    Upload {
        data: Vec<u8>,
        kind: &'static str,
        shown: Option<TextureHandle>,
    },
    /// One the account had before.
    Earlier(RecentAvatar),
    /// On another site.
    Linked(String),
    Removed,
}

impl Picture {
    /// It is sent as a request of its own.
    pub fn uploads(&self) -> bool {
        matches!(self, Self::Upload { .. } | Self::Earlier(_))
    }

    /// The address it is saved as with the profile, "" for none.
    pub fn address(&self) -> Option<&str> {
        match self {
            Self::Linked(address) => Some(address),
            Self::Removed => Some(""),
            _ => None,
        }
    }

    pub fn send_avatar(&self, app: &AppCtx) {
        match self {
            Self::Upload { data, kind, .. } => app.client.upload_avatar(kind, data.clone()),
            Self::Earlier(earlier) => app.client.use_recent_avatar(earlier.file),
            _ => {}
        }
    }

    pub fn send_banner(&self, app: &AppCtx) {
        if let Self::Upload { data, kind, .. } = self {
            app.client.upload_banner(kind, data.clone());
        }
    }

    fn chosen(&self) -> Option<&TextureHandle> {
        match self {
            Self::Upload { shown, .. } => shown.as_ref(),
            _ => None,
        }
    }

    /// The address its picture is loaded from, `saved` being the account's.
    fn url<'a>(&'a self, saved: Option<&'a str>) -> Option<&'a str> {
        match self {
            Self::Saved => saved,
            Self::Earlier(earlier) => Some(&earlier.url),
            Self::Linked(address) => Some(address),
            Self::Upload { .. } | Self::Removed => None,
        }
    }

    /// There is a picture to take away.
    pub fn exists(&self, saved: Option<&str>) -> bool {
        self.chosen().is_some() || self.url(saved).is_some()
    }
}

#[derive(Default)]
struct Address {
    typed: String,
    /// Why it is no address of a picture.
    refused: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Pictures {
    pub avatar: Picture,
    pub banner: Picture,
    /// The picked or dropped file on its way through the crop dialog.
    flow: Option<(Which, ImageFlow)>,
    /// Why the last file was not taken.
    failure: Option<String>,
    menu: bool,
    /// "Von Webadresse", while it is open.
    address: Option<Address>,
    /// The picture the earlier ones were last read for: they change
    /// whenever it does (GEL-332).
    earlier_for: Option<Option<String>>,
    /// Where the banner was last frame: a file dropped there is the banner,
    /// anywhere else on the page the picture.
    pub banner_at: Option<Rect>,
    /// The picture's place, over the banner's lower edge.
    pub avatar_at: Option<Rect>,
    /// A file dragged over the page would land there.
    pub target: Option<Which>,
}

impl Pictures {
    pub fn discard(&mut self) {
        self.avatar = Picture::Saved;
        self.banner = Picture::Saved;
        self.failure = None;
    }

    pub fn pick(&mut self, ctx: &egui::Context, which: Which) {
        if self.flow.is_some() {
            return;
        }
        let (title, target) = match which {
            Which::Avatar => (texts::profile_pick_label(), CropTarget::AVATAR),
            Which::Banner => (texts::card_banner_pick_label(), CropTarget::BANNER),
        };
        let flow = ImageFlow::pick(ctx, title, target).animated(which == Which::Avatar);
        self.flow = Some((which, flow));
        self.failure = None;
    }

    /// The picked or dropped file of this frame. `busy`: a save runs with
    /// the pictures as they are.
    pub fn follow(&mut self, ui: &Ui, busy: bool) {
        let ctx = ui.ctx();
        if let Some((which, flow)) = self.flow.take() {
            let (next, event) = flow.step(ctx);
            self.flow = next.map(|flow| (which, flow));
            match event {
                Some(ImageEvent::Ready(data, kind)) => self.chosen(ctx, which, data, kind),
                Some(ImageEvent::Failed(why)) => self.failure = Some(why),
                Some(ImageEvent::Applied) | None => {}
            }
        }
        let covered = modal::any_open(ctx);
        if !covered {
            crate::drops::form_takes(ctx);
        }
        self.target = None;
        if busy || self.flow.is_some() {
            return;
        }
        let at = ui.input(|i| i.pointer.latest_pos());
        let on = match at.zip(self.banner_at) {
            Some((at, banner))
                if banner.contains(at) && !self.avatar_at.is_some_and(|r| r.contains(at)) =>
            {
                Which::Banner
            }
            _ => Which::Avatar,
        };
        if let Some(file) = controls::dropped_image_on_page(ctx) {
            let target = match on {
                Which::Avatar => CropTarget::AVATAR,
                Which::Banner => CropTarget::BANNER,
            };
            let flow = ImageFlow::open(ctx, file, target).animated(on == Which::Avatar);
            self.flow = Some((on, flow));
            self.failure = None;
        } else if !covered && crate::drops::hovering(ctx) {
            self.target = Some(on);
        }
    }

    fn chosen(&mut self, ctx: &egui::Context, which: Which, data: Vec<u8>, kind: &'static str) {
        let shown = crate::images::decode(&data).map(|image| {
            let name = "gelabber-chosen-picture";
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        });
        let picture = Picture::Upload { data, kind, shown };
        match which {
            Which::Avatar => self.avatar = picture,
            Which::Banner => self.banner = picture,
        }
    }

    /// The account's picture as it is to be.
    pub fn avatar<'a>(&'a self, user: &'a User, name: &'a str, images: &'a Images) -> Avatar<'a> {
        Avatar::new(Some(user.id), name)
            .image(self.avatar.url(user.avatar_url.as_deref()), images)
            .picture(self.avatar.chosen())
    }

    pub fn banner(&self, ui: &Ui, user: &User, images: &Images) -> Option<TextureHandle> {
        if let Some(chosen) = self.banner.chosen() {
            return Some(chosen.clone());
        }
        let url = self.banner.url(user.banner_url.as_deref())?.trim();
        match images.get(ui.ctx(), url) {
            ImageState::Ready(texture) if is_uploaded_banner(url) => Some(texture),
            _ => None,
        }
    }

    /// Why a file was not taken, under the card.
    pub fn failure(&self, ui: &mut Ui) {
        if let Some(why) = &self.failure {
            ui.add_space(space::S2);
            controls::failed(ui, "profile-picture-failed", why);
        }
    }

    pub fn toggle_menu(&mut self) {
        self.menu = !self.menu;
    }

    /// The menu of the picture at `anchor`: another one, one it had before,
    /// one of another site, or none.
    pub fn menu(&mut self, ui: &Ui, app: &mut AppCtx, user: &User, anchor: Rect) {
        let ctx = ui.ctx().clone();
        if self.earlier_for.as_ref() != Some(&user.avatar_url) {
            self.earlier_for = Some(user.avatar_url.clone());
            app.client.load_recent_avatars();
        }
        if self.address.is_some() {
            self.address_dialog(&ctx);
        }
        if !self.menu {
            return;
        }
        let earlier = app
            .client
            .with_state(|s| s.recent_avatars.clone())
            .unwrap_or_default();
        let chosen: Option<Uuid> = match &self.avatar {
            Picture::Earlier(earlier) => Some(earlier.file),
            _ => None,
        };
        let removes = self.avatar.exists(user.avatar_url.as_deref());
        let popover = Popover::new("profile-picture-menu", anchor).max_width(272.0);
        let shown = popover.show(&ctx, |ui| {
            if menu_item(ui, Some(Icon::Image), texts::profile_upload(), false).clicked() {
                self.pick(&ctx, Which::Avatar);
                return true;
            }
            if menu_item(ui, Some(Icon::Link), texts::profile_from_address(), false).clicked() {
                let typed = match &self.avatar {
                    Picture::Linked(address) => address.clone(),
                    _ => String::new(),
                };
                self.address = Some(Address {
                    typed,
                    refused: None,
                });
                return true;
            }
            if removes && menu_item(ui, Some(Icon::Trash), common::remove(), false).clicked() {
                self.avatar = match user.avatar_url {
                    Some(_) => Picture::Removed,
                    None => Picture::Saved,
                };
                return true;
            }
            if earlier.is_empty() {
                return false;
            }
            ui.add_space(space::S2);
            match recent_avatars::show(ui, app, &earlier, user, chosen) {
                Some(Pick::Use(file)) => {
                    let picked = earlier.iter().find(|earlier| earlier.file == file);
                    self.avatar = picked.cloned().map_or(Picture::Saved, Picture::Earlier);
                    true
                }
                Some(Pick::Remove(file)) => {
                    if chosen == Some(file) {
                        self.avatar = Picture::Saved;
                    }
                    app.client.remove_recent_avatar(file);
                    false
                }
                None => false,
            }
        });
        if shown != Some(false) {
            self.menu = false;
        }
    }

    /// "Von Webadresse": the picture stays on its site.
    fn address_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.address.take() else {
            return;
        };
        let (mut submitted, mut cancelled) = (false, false);
        let empty = dialog.typed.trim().is_empty();
        let mut footer = |ui: &mut Ui| {
            let main = Button::new(common::crop_apply()).primary().disabled(empty);
            let pressed = modal::buttons(ui, main, None);
            submitted = pressed.main.clicked();
            cancelled = pressed.cancel.clicked();
        };
        let title = texts::profile_from_address();
        let output = Modal::new("profile-picture-address", title).show(
            ctx,
            |ui| {
                let message = dialog.refused.map(|code| field_message("avatar_url", code));
                let field = TextField::new("avatar_url", &mut dialog.typed)
                    .label(texts::profile_address())
                    .placeholder(texts::profile_address_placeholder())
                    .hint(Some(texts::profile_address_hint()))
                    .error(message.as_deref())
                    .autofocus(true)
                    .show(ui);
                if field.response.changed() {
                    dialog.refused = None;
                }
                field.submitted
            },
            Some(&mut footer),
        );
        if cancelled || output.close_requested {
            return;
        }
        if (submitted || output.inner) && !empty {
            dialog.refused = validate_avatar_url(&dialog.typed);
            if dialog.refused.is_none() {
                self.avatar = Picture::Linked(dialog.typed.trim().to_owned());
                return;
            }
        }
        self.address = Some(dialog);
    }
}
