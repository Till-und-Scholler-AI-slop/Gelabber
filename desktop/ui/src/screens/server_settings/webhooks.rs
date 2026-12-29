//! The webhooks of a server's text channels (GEL-337; web
//! pages/ServerWebhooks.tsx): the section "Integrationen" lists all of them,
//! "Kanal bearbeiten" those of its channel. An address shows once, in the
//! dialog of the call that made it.

use egui::{Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    ApiError, AuthorKind, Channel, ChannelKind, NewWebhook, ServerDetail, Webhook, WebhookPatch,
};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::account_form::{Form, PictureChange, Pictured, Secret};
use super::{Load, list_top, medium_date, row_frame};
use crate::app::AppCtx;
use crate::bot_label::BotLabel;
use crate::icons::Icon;
use crate::platform::update::REPOSITORY;
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::shell::common::line;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{Avatar, Button, IconButton, InlineStatus, Link, Modal};

/// How many a channel and all channels of a server may have.
const PER_CHANNEL: usize = 10;
const PER_SERVER: usize = 50;

/// The keys of the questions before a webhook's address ends.
const NEW_TOKEN: &str = "server-webhook-token";
const DELETE: &str = "server-webhook-delete";

const CHANNEL_SELECT: &str = "server-webhook-channel";

/// The list and its dialogs, afresh on every visit.
#[derive(Default)]
pub(crate) struct Webhooks {
    /// Only this channel's.
    channel: Option<Uuid>,
    list: Option<Vec<Webhook>>,
    load: Load<Vec<Webhook>>,
    /// The last answer to the list was an error.
    failed: bool,
    status: Status,
    /// The webhook the open question is about.
    asking: Option<Uuid>,
    /// A new address on its way.
    token: Load<NewWebhook>,
    deleting: Option<(Uuid, Pending<Result<(), ApiError>>)>,
    dialog: Option<Dialog>,
    /// Changes that apply at once, still on their way when their dialog
    /// closed.
    late: Vec<Pending<Result<Webhook, ApiError>>>,
    secret: Option<Secret>,
}

impl Webhooks {
    pub(crate) fn of_channel(channel: Uuid) -> Self {
        Self {
            channel: Some(channel),
            ..Self::default()
        }
    }

    /// A dialog or question of the list is open over what shows it.
    pub(crate) fn covers(&self, ctx: &egui::Context) -> bool {
        self.dialog.is_some() || self.secret.is_some() || controls::asking(ctx)
    }

    fn reload(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.load = Some(Pending::spawn(app.client, async move {
            http.webhooks(server).await
        }));
    }

    /// Reads the list once, and takes up what the questions and the server
    /// answered.
    pub(crate) fn poll(&mut self, ui: &Ui, app: &AppCtx, server: Uuid) {
        if self.list.is_none() && self.load.is_none() && !self.failed {
            self.reload(app, server);
        }
        match poll(&mut self.load) {
            Some(Ok(list)) => {
                self.failed = false;
                self.list = Some(list);
            }
            Some(Err(_)) => self.failed = true,
            None => {}
        }
        for key in [NEW_TOKEN, DELETE] {
            if let Some(answer) = controls::answer(ui.ctx(), key)
                && let Some(webhook) = self.asking.take()
                && answer
            {
                self.confirmed(app, key, webhook);
            }
        }
        match poll(&mut self.token) {
            Some(Ok(made)) => self.made(app, made),
            Some(Err(e)) if e.code() == "permission_not_held" => {
                self.status.error(ui, texts::webhooks_token_refused());
            }
            Some(Err(e)) => self.refused(ui, &e),
            None => {}
        }
        for pending in std::mem::take(&mut self.late) {
            match pending.take() {
                None => self.late.push(pending),
                // Not one deleted meanwhile.
                Some(Ok(webhook)) if self.find(webhook.id).is_some() => self.put(webhook),
                Some(Ok(_)) => {}
                Some(Err(e)) if e.code() == "permission_not_held" => {
                    self.status.error(ui, texts::webhooks_mentions_refused());
                }
                Some(Err(e)) => self.refused(ui, &e),
            }
        }
        if let Some((webhook, pending)) = self.deleting.take() {
            match pending.take() {
                None => self.deleting = Some((webhook, pending)),
                Some(Ok(())) => {
                    if let Some(list) = &mut self.list {
                        list.retain(|w| w.id != webhook);
                    }
                }
                Some(Err(e)) => self.refused(ui, &e),
            }
        }
    }

    fn confirmed(&mut self, app: &AppCtx, key: &str, webhook: Uuid) {
        self.status.clear();
        let Some(channel) = self.find(webhook).map(|w| w.channel_id) else {
            return;
        };
        let http = app.client.http().clone();
        if key == DELETE {
            let deleting = Pending::spawn(app.client, async move {
                http.delete_webhook(channel, webhook).await
            });
            self.deleting = Some((webhook, deleting));
        } else {
            self.token = Some(Pending::spawn(app.client, async move {
                http.new_webhook_token(channel, webhook).await
            }));
        }
    }

    fn refused(&mut self, ui: &Ui, error: &ApiError) {
        let failure = Failure::from_api(error);
        self.status
            .error(ui, failure_message(&failure, chrono::Utc::now()));
    }

    fn find(&self, id: Uuid) -> Option<&Webhook> {
        self.list.as_ref()?.iter().find(|w| w.id == id)
    }

    /// The webhook as the server answered it.
    fn put(&mut self, webhook: Webhook) {
        let list = self.list.get_or_insert_default();
        match list.iter_mut().find(|w| w.id == webhook.id) {
            Some(known) => *known = webhook,
            None => list.push(webhook),
        }
    }

    fn made(&mut self, app: &AppCtx, made: NewWebhook) {
        self.secret = Some(Secret {
            title: texts::webhooks_secret_title(&made.webhook.name),
            lead: texts::webhooks_secret_lead(),
            field: texts::webhooks_secret_field(),
            copy: texts::webhooks_secret_copy(),
            value: made.address(app.client.http().base()),
            copied: false,
        });
        self.put(made.webhook);
    }

    pub(crate) fn dialogs(&mut self, ctx: &egui::Context, app: &mut AppCtx, detail: &ServerDetail) {
        if let Some(mut dialog) = self.dialog.take() {
            // The webhook as the list has it now; deleted meanwhile, it closes.
            let webhook = dialog.webhook.and_then(|id| self.find(id).cloned());
            if dialog.webhook.is_none() || webhook.is_some() {
                let channels = self.channels(detail);
                match dialog.show(ctx, app, &channels, webhook.as_ref()) {
                    Next::Stay => self.dialog = Some(dialog),
                    Next::Changed(webhook) => {
                        self.put(webhook);
                        self.dialog = Some(dialog);
                    }
                    Next::Saved(webhook) => {
                        self.late.extend(dialog.applying());
                        self.put(webhook);
                    }
                    Next::Made(made) => self.made(app, made),
                    Next::Close => self.late.extend(dialog.applying()),
                }
            }
        }
        if let Some(secret) = &mut self.secret
            && !secret.show(ctx)
        {
            self.secret = None;
        }
    }

    /// Where a new webhook can post.
    fn channels<'a>(&self, detail: &'a ServerDetail) -> Vec<&'a Channel> {
        let shown = |c: &&Channel| match self.channel {
            Some(channel) => c.id == channel,
            None => c.kind == ChannelKind::Text,
        };
        detail.channels.iter().filter(shown).collect()
    }

    /// "Integrationen" at the end of "Kanal bearbeiten": what it changes
    /// applies at once, so a line keeps it apart from what "Speichern" saves.
    pub(crate) fn channel_section(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let c = Theme::of(ui.ctx()).c;
        let top = ui.cursor().min;
        let line = top.x..=top.x + ui.available_width();
        crate::widgets::rule_h(ui.painter(), c.border, line, top.y);
        ui.add_space(space::S5);
        text::label(ui, texts::section_integrations(), text::UI, c.text);
        ui.add_space(space::S1);
        said(ui, "webhooks-about", texts::webhooks_channel_hint());
        ui.add_space(space::S3);
        self.section(ui, app, detail);
    }

    pub(super) fn section(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let Some(list) = &self.list else {
            if !self.failed {
                controls::hint(ui, texts::webhooks_loading());
            } else if crate::widgets::load_error(
                ui,
                texts::webhooks_load_failed(),
                self.load.is_some(),
            ) {
                self.reload(app, detail.server.id);
            }
            return;
        };
        let shown = |w: &&Webhook| self.channel.is_none_or(|channel| w.channel_id == channel);
        let list: Vec<Webhook> = list.iter().filter(shown).cloned().collect();
        let max = self.channel.map_or(PER_SERVER, |_| PER_CHANNEL);
        let full = list.len() >= max;
        let nowhere = self.channels(detail).is_empty();
        controls::row(ui, 12.0, 36.0, |ui| {
            let create = Button::new(texts::webhooks_create())
                .small()
                .disabled(full || nowhere);
            if ui.add(create).clicked() {
                self.status.clear();
                let first = self.channels(detail).first().map(|c| c.id);
                self.dialog = Some(Dialog::new(None, first));
            }
            let said = texts::bots_count(list.len(), max);
            let muted = Theme::of(ui.ctx()).c.muted;
            let block = Block::single(ui, &said, controls::HINT, muted);
            let (rect, read) = ui.allocate_exact_size(block.size(), Sense::hover());
            block.paint(ui.painter(), rect.min);
            crate::widgets::announce(&read, egui::Role::Label, &said);
            let docs = Link::new(texts::webhooks_docs())
                .style(controls::HINT)
                .external();
            if ui.add(docs).clicked() {
                let url = format!("{REPOSITORY}/blob/main/docs/native/webhook-api.md");
                crate::platform::open_link(ui.ctx(), &url);
            }
        });
        if full {
            ui.add_space(space::S2);
            said(ui, "webhooks-full", texts::webhooks_full());
        }
        if let Some((m, t)) = self.status.current(ui) {
            ui.add_space(space::S2);
            ui.add(InlineStatus::new(Some(&m), t));
        }
        ui.add_space(14.0);
        if list.is_empty() {
            let none = match self.channel {
                Some(_) => texts::webhooks_empty_channel(),
                None => texts::webhooks_empty(),
            };
            said(ui, "webhooks-empty", none);
            return;
        }
        list_top(ui);
        for webhook in &list {
            self.row(ui, app, detail, webhook);
        }
    }

    fn row(&mut self, ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, webhook: &Webhook) {
        let c = Theme::of(ui.ctx()).c;
        let rect = row_frame(ui);
        let middle = rect.top() + 27.5;
        let picture = Rect::from_min_size(pos2(rect.left(), middle - 16.0), Vec2::splat(32.0));
        Avatar::new(Some(webhook.id), &webhook.name)
            .image(webhook.avatar_url.as_deref(), app.images)
            .paint(ui, picture);
        let width = 3.0 * control::SM + 2.0 * 8.0;
        let place = Rect::from_min_size(
            pos2(rect.right() - width, middle - control::SM / 2.0),
            vec2(width, control::SM),
        );
        self.buttons(ui, webhook, place);

        let left = picture.right() + 12.0;
        let room = (place.left() - 12.0 - left).max(0.0);
        let channel = detail
            .channels
            .iter()
            .find(|c| self.channel.is_none() && c.id == webhook.channel_id)
            .map(|c| format!("#{}", c.name()));
        let about = [
            channel,
            Some(texts::webhooks_address_end(&webhook.token_end)),
            Some(texts::bots_created(
                webhook.created_by.as_ref().map(|by| by.name.as_str()),
                &medium_date(webhook.created_at),
            )),
        ];
        let about = about.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let label = BotLabel::of(ui, AuthorKind::Webhook);
        let label_w = crate::bot_label::width(label.as_ref());
        let name = line(
            ui,
            &webhook.name,
            text::UI,
            c.text,
            (room - label_w).max(0.0),
        );
        let hint = line(ui, &about, controls::HINT, c.muted, room);
        let y = middle - (name.height() + 2.0 + hint.height()) / 2.0;
        name.paint(ui.painter(), pos2(left, y));
        if let Some(label) = &label {
            label.paint(ui, pos2(left + name.width(), y + name.height() / 2.0));
        }
        hint.paint(ui.painter(), pos2(left, y + name.height() + 2.0));
        let read = ui.interact(
            Rect::from_min_size(pos2(left, rect.top()), vec2(room, 55.0)),
            ui.make_persistent_id(("server-webhook", webhook.id)),
            Sense::hover(),
        );
        let said = format!("{} {about}", webhook.name);
        crate::widgets::announce(&read, egui::Role::Label, &said);
        if hint.width() >= room - 1.0 {
            read.on_hover_text(&about);
        }
    }

    fn buttons(&mut self, ui: &mut Ui, webhook: &Webhook, place: Rect) {
        let busy = self.token.is_some() || self.deleting.is_some();
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        controls::place(ui, UiBuilder::new().max_rect(place).layout(layout), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let button = |ui: &mut Ui, icon, label: &str| {
                let button = IconButton::new(icon, label)
                    .size(control::SM)
                    .disabled(busy);
                ui.add(button).clicked()
            };
            if button(ui, Icon::Pencil, &texts::bots_edit_label(&webhook.name)) {
                self.status.clear();
                self.dialog = Some(Dialog::new(Some(webhook), None));
            }
            let mut ask = |ui: &Ui, key, title: &str, message, confirm| {
                self.asking = Some(webhook.id);
                controls::ask(
                    ui.ctx(),
                    Confirm::danger(key, format!("{title}?"), Some(message), confirm),
                );
            };
            let label = texts::webhooks_token_label(&webhook.name);
            if button(ui, Icon::Key, &label) {
                let confirm = texts::webhooks_token_confirm();
                let message = texts::webhooks_token_message();
                ask(ui, NEW_TOKEN, &label, message, confirm);
            }
            let label = texts::bots_delete_label(&webhook.name);
            if button(ui, Icon::Trash, &label) {
                let message = texts::webhooks_delete_message();
                ask(ui, DELETE, &label, message, common::delete());
            }
        });
    }
}

/// A hint that screen readers read out.
fn said(ui: &mut Ui, id: &'static str, text: &str) {
    let muted = Theme::of(ui.ctx()).c.muted;
    let width = ui.available_width();
    controls::read_paragraph(
        ui,
        id,
        egui::Role::Label,
        text,
        controls::HINT,
        muted,
        width,
    );
}

/// What a frame of the dialog leads to.
enum Next {
    Stay,
    /// The picture or the mentions changed; the dialog stays.
    Changed(Webhook),
    Saved(Webhook),
    Made(NewWebhook),
    Close,
}

/// The dialog of a new webhook, or of a webhook's name, picture and
/// mentions. The latter two apply at once.
struct Dialog {
    /// The webhook to change; `None` creates one.
    webhook: Option<Uuid>,
    form: Form,
    /// Where a new one posts, as the select holds it.
    channel: String,
    creating: Load<NewWebhook>,
    renaming: Load<Webhook>,
    picture: Load<Webhook>,
    /// What the switch was turned to.
    mentions: Option<(bool, Pending<Result<Webhook, ApiError>>)>,
}

impl Dialog {
    fn new(webhook: Option<&Webhook>, channel: Option<Uuid>) -> Self {
        Self {
            webhook: webhook.map(|w| w.id),
            form: Form::new(webhook.map_or("", |w| &w.name)),
            channel: channel.map(|c| c.to_string()).unwrap_or_default(),
            creating: None,
            renaming: None,
            picture: None,
            mentions: None,
        }
    }

    /// What applies without "Speichern" and has no answer yet.
    fn applying(self) -> impl Iterator<Item = Pending<Result<Webhook, ApiError>>> {
        let mentions = self.mentions.map(|(_, pending)| pending);
        self.picture.into_iter().chain(mentions)
    }

    /// What the server answered meanwhile.
    fn poll(&mut self) -> Option<Next> {
        match poll(&mut self.creating) {
            Some(Ok(made)) => return Some(Next::Made(made)),
            Some(Err(e)) => self.form.failed(&e),
            None => {}
        }
        match poll(&mut self.renaming) {
            Some(Ok(webhook)) => return Some(Next::Saved(webhook)),
            Some(Err(e)) => self.form.failed(&e),
            None => {}
        }
        match poll(&mut self.picture) {
            Some(Ok(webhook)) => return Some(Next::Changed(webhook)),
            Some(Err(e)) => self.form.failed(&e),
            None => {}
        }
        let (on, pending) = self.mentions.take()?;
        match pending.take() {
            None => self.mentions = Some((on, pending)),
            Some(Ok(webhook)) => return Some(Next::Changed(webhook)),
            Some(Err(e)) if e.code() == "permission_not_held" => {
                self.form.refuse(texts::webhooks_mentions_refused());
            }
            Some(Err(e)) => self.form.failed(&e),
        }
        None
    }

    fn show(
        &mut self,
        ctx: &egui::Context,
        app: &mut AppCtx,
        channels: &[&Channel],
        webhook: Option<&Webhook>,
    ) -> Next {
        if let Some(next) = self.poll() {
            return next;
        }
        controls::select_takes_escape(ctx, CHANNEL_SELECT);
        let pending = self.creating.is_some() || self.renaming.is_some();
        let (title, submit, waiting) = match webhook {
            None => (
                texts::webhooks_create(),
                texts::webhooks_create(),
                texts::bots_creating(),
            ),
            Some(_) => (
                texts::webhooks_edit(),
                common::save(),
                texts::general_saving(),
            ),
        };
        let mut change = self.form.picked(ctx);
        let output = Modal::new("server-webhook", title)
            .covered(self.form.covered())
            .show(
                ctx,
                |ui| {
                    if let Some(webhook) = webhook {
                        let of = Pictured {
                            id: webhook.id,
                            name: &webhook.name,
                            url: webhook.avatar_url.as_deref(),
                            pick: texts::webhooks_picture_pick(),
                        };
                        let saving = self.picture.is_some();
                        change = change
                            .take()
                            .or(self.form.picture_row(ui, app, &of, saving));
                        ui.add_space(space::S3);
                        self.mentions_row(ui, app, webhook);
                        ui.add_space(space::S5);
                    }
                    let entered = self.form.name_field(ui, "server-webhook-name");
                    ui.add_space(space::S5);
                    if webhook.is_none() && channels.len() > 1 {
                        self.channel_field(ui, channels);
                        ui.add_space(space::S5);
                    }
                    let waiting = pending.then_some(waiting);
                    let (submitted, cancelled) = self.form.actions(ui, submit, waiting);
                    (entered || submitted, cancelled)
                },
                None,
            );
        if let Some((webhook, change)) = webhook.zip(change) {
            self.save_picture(app, webhook, change);
        }
        let (submitted, cancelled) = output.inner;
        // What is on its way happens anyway, and a new one's secret shows
        // only with this answer: the dialog waits for it.
        if pending {
            return Next::Stay;
        }
        if cancelled || output.close_requested {
            return Next::Close;
        }
        if submitted {
            self.submit(app, webhook);
        }
        Next::Stay
    }

    fn channel_field(&mut self, ui: &mut Ui, channels: &[&Channel]) {
        let label = texts::webhooks_channel_label();
        text::label(ui, label, text::UI, Theme::of(ui.ctx()).c.text);
        ui.add_space(6.0);
        let options: Vec<(String, String)> = channels
            .iter()
            .map(|c| (c.id.to_string(), format!("#{}", c.name())))
            .collect();
        controls::select_named(ui, CHANNEL_SELECT, Some(label), &options, &mut self.channel);
    }

    fn mentions_row(&mut self, ui: &mut Ui, app: &AppCtx, webhook: &Webhook) {
        let mut on = self
            .mentions
            .as_ref()
            .map_or(webhook.allow_mentions, |(on, _)| *on);
        let turned = controls::switch_row(
            ui,
            "server-webhook-mentions",
            texts::webhooks_mentions(),
            Some(texts::webhooks_mentions_hint()),
            &mut on,
            self.mentions.is_some(),
        );
        if turned {
            let patch = WebhookPatch {
                allow_mentions: Some(on),
                ..WebhookPatch::default()
            };
            self.mentions = Some((on, update(app, webhook, patch)));
        }
    }

    fn submit(&mut self, app: &AppCtx, webhook: Option<&Webhook>) {
        let Some(name) = self.form.checked_name() else {
            return;
        };
        if let Some(webhook) = webhook {
            let patch = WebhookPatch {
                name: Some(name),
                ..WebhookPatch::default()
            };
            self.renaming = Some(update(app, webhook, patch));
        } else if let Ok(channel) = self.channel.parse() {
            let http = app.client.http().clone();
            self.creating = Some(Pending::spawn(app.client, async move {
                http.create_webhook(channel, &name).await
            }));
        }
    }

    fn save_picture(&mut self, app: &AppCtx, webhook: &Webhook, change: PictureChange) {
        let http = app.client.http().clone();
        let (channel, id) = (webhook.channel_id, webhook.id);
        self.picture = Some(Pending::spawn(app.client, async move {
            match change {
                PictureChange::Upload(data, kind) => {
                    http.upload_webhook_picture(channel, id, kind, data).await
                }
                PictureChange::Remove => http.remove_webhook_picture(channel, id).await,
            }
        }));
    }
}

fn update(
    app: &AppCtx,
    webhook: &Webhook,
    patch: WebhookPatch,
) -> Pending<Result<Webhook, ApiError>> {
    let http = app.client.http().clone();
    let (channel, id) = (webhook.channel_id, webhook.id);
    Pending::spawn(app.client, async move {
        http.update_webhook(channel, id, &patch).await
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, Reply, SPIELE, click, click_last, launcher, wait_for,
        wait_for_label, wait_for_text, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    const CI: &str = "00000000-0000-4000-8000-0000000000e9";
    const ABOUT: &str = "Adresse endet auf Ab12 · Erstellt von Lena am 01.12.2026";

    fn webhook(id: &str, channel: &str, name: &str) -> Value {
        json!({
            "id": id, "channel_id": channel, "name": name, "avatar_url": null,
            "allow_mentions": false, "token_end": "Ab12",
            "created_by": {"id": LENA, "name": "Lena"},
            "created_at": "2026-12-01T12:00:00Z"
        })
    }

    /// Requests with their bodies.
    type Sent = Arc<Mutex<Vec<(String, Value)>>>;

    fn sent_to(sent: &Sent, line: &str) -> Option<Value> {
        let sent = sent.lock();
        sent.iter().find(|(l, _)| l == line).map(|(_, b)| b.clone())
    }

    /// Wohnzimmer with `webhooks`. Mentions are refused, as to someone who
    /// may not mention everyone.
    fn api(sent: &Sent, webhooks: Vec<Value>) -> FakeApi {
        let sent = sent.clone();
        FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("GET", format!("/servers/{HOME}/webhooks").as_str()) {
                return Some(Reply::json(json!(webhooks)));
            }
            if let Some((channel, rest)) = path
                .strip_prefix("/channels/")
                .and_then(|p| p.split_once("/webhooks"))
            {
                let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                sent.lock().push((format!("{method} {path}"), body.clone()));
                let named = |name: &Value| webhook(CI, channel, name.as_str().unwrap_or("CI"));
                return Some(match method {
                    "POST" => {
                        let mut made = named(&body["name"]);
                        made["token"] = "geheim".into();
                        let status = if rest.is_empty() { 201 } else { 200 };
                        Reply::status(status, made)
                    }
                    "PATCH" if body["allow_mentions"] == true => {
                        Reply::error(403, "permission_not_held")
                    }
                    "PATCH" => Reply::json(named(&body["name"])),
                    "DELETE" if rest.ends_with("/avatar") => Reply::json(named(&Value::Null)),
                    _ => Reply::status(204, Value::Null),
                });
            }
            workspace(method, path)
        })
    }

    fn settings() -> String {
        format!("/s/{HOME}/settings")
    }

    /// The address's field, while its dialog shows.
    fn address(h: &Harness<'_, Launcher>) -> Option<String> {
        h.query_by_role_and_label(Role::TextInput, "Adresse")
            .and_then(|n| n.accesskit_node().value())
    }

    fn shows_address(h: &Harness<'_, Launcher>) -> bool {
        address(h).is_some_and(|a| a.ends_with(&format!("/api/webhooks/{CI}/geheim")))
    }

    /// Scrolls to the button first: Integrationen is far down the page.
    fn click_far(harness: &mut Harness<'_, Launcher>, label: &str) {
        harness.get_by_label(label).scroll_to_me();
        harness.run_steps(4);
        click(harness, label);
    }

    #[test]
    fn the_documentation_opens_in_the_browser() {
        let _config = TempConfig::new("server-webhooks-docs");
        let opened = crate::platform::open_testing::Recording::start();
        let api = api(&Sent::default(), Vec::new());
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "Dieser Server hat noch keine Webhooks.");
        click_far(&mut harness, super::texts::webhooks_docs());
        assert_eq!(
            opened.opened(),
            [format!(
                "{}/blob/main/docs/native/webhook-api.md",
                super::REPOSITORY
            )]
        );
    }

    /// The whole address shows until "Fertig", then only its end.
    #[test]
    fn a_new_webhooks_address_shows_once() {
        let _config = TempConfig::new("server-webhooks-create");
        let sent: Sent = Arc::default();
        let api = api(&sent, Vec::new());
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "Dieser Server hat noch keine Webhooks.");
        click_far(&mut harness, "Webhook erstellen");
        wait_for(&mut harness, "the name's field", |h| {
            h.query_all_by_label("Name")
                .any(|n| n.accesskit_node().is_focused())
        });
        harness.event(egui::Event::Text("CI".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the address", shows_address);
        harness.get_by_label("Adresse von CI");
        assert_eq!(
            sent_to(&sent, &format!("POST /channels/{ALLGEMEIN}/webhooks")),
            Some(json!({"name": "CI"}))
        );
        click_last(&mut harness, Role::Button, "Adresse kopieren");
        click_last(&mut harness, Role::Button, "Fertig");
        wait_for(&mut harness, "the dialog to close", |h| {
            address(h).is_none()
        });
        wait_for_label(&mut harness, &format!("CI #allgemein · {ABOUT}"));
    }

    /// Closed meanwhile, the address would be lost: it never shows again.
    #[test]
    fn the_dialog_waits_for_the_address_of_a_webhook_on_its_way() {
        let _config = TempConfig::new("server-webhooks-cancel");
        let sent: Sent = Arc::default();
        let api = api(&sent, Vec::new());
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "Dieser Server hat noch keine Webhooks.");
        click_far(&mut harness, "Webhook erstellen");
        wait_for(&mut harness, "the name's field", |h| {
            h.query_all_by_label("Name")
                .any(|n| n.accesskit_node().is_focused())
        });
        harness.event(egui::Event::Text("CI".into()));
        harness.run_steps(2);
        // The stand-in answers once it can note the request.
        let held = sent.lock();
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        drop(held);
        wait_for(&mut harness, "the address", shows_address);
    }

    /// The switch falls back when the server refuses it; the name still
    /// saves.
    #[test]
    fn a_webhook_is_renamed_and_mentions_can_be_refused() {
        let _config = TempConfig::new("server-webhooks-edit");
        let sent: Sent = Arc::default();
        let api = api(&sent, vec![webhook(CI, ALLGEMEIN, "CI")]);
        let one = format!("PATCH /channels/{ALLGEMEIN}/webhooks/{CI}");
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, &format!("CI #allgemein · {ABOUT}"));
        click_far(&mut harness, "CI bearbeiten");
        wait_for_label(&mut harness, "Webhook bearbeiten");
        click_last(&mut harness, Role::Switch, "Erwähnungen erlauben");
        wait_for_text(
            &mut harness,
            "Das kann nur einschalten, wer selbst alle erwähnen darf.",
        );
        assert_eq!(sent_to(&sent, &one), Some(json!({"allow_mentions": true})));
        sent.lock().clear();

        click_last(&mut harness, Role::TextInput, "Name");
        harness.run_steps(2);
        harness.key_press(egui::Key::End);
        harness.event(egui::Event::Text(" Nord".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for_label(&mut harness, &format!("CI Nord #allgemein · {ABOUT}"));
        assert_eq!(sent_to(&sent, &one), Some(json!({"name": "CI Nord"})));
    }

    /// Closed before the server answered: the list still learns of it.
    #[test]
    fn a_picture_saved_after_its_dialog_closed_reaches_the_list() {
        let _config = TempConfig::new("server-webhooks-picture");
        let sent: Sent = Arc::default();
        let mut pictured = webhook(CI, ALLGEMEIN, "CI");
        pictured["avatar_url"] = "/api/avatars/webhook".into();
        let api = api(&sent, vec![pictured]);
        let mut harness = launcher(&api, &settings());
        let removable = |h: &Harness<'_, Launcher>| {
            h.query_by_role_and_label(Role::Button, "Entfernen")
                .is_some()
        };
        wait_for_label(&mut harness, &format!("CI #allgemein · {ABOUT}"));
        click_far(&mut harness, "CI bearbeiten");
        wait_for(&mut harness, "the picture", removable);
        // The stand-in answers once it can note the request.
        let held = sent.lock();
        click_last(&mut harness, Role::Button, "Entfernen");
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the dialog to close", |h| {
            h.query_by_label("Webhook bearbeiten").is_none()
        });
        drop(held);
        click_far(&mut harness, "CI bearbeiten");
        wait_for_label(&mut harness, "Webhook bearbeiten");
        wait_for(&mut harness, "no picture", |h| !removable(h));
    }

    /// Both end the address, so both ask first.
    #[test]
    fn a_new_address_and_deleting_ask_first() {
        let _config = TempConfig::new("server-webhooks-end");
        let sent: Sent = Arc::default();
        let api = api(&sent, vec![webhook(CI, ALLGEMEIN, "CI")]);
        let one = format!("/channels/{ALLGEMEIN}/webhooks/{CI}");
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, &format!("CI #allgemein · {ABOUT}"));

        click_far(&mut harness, "Neue Adresse für CI");
        wait_for_label(&mut harness, "Neue Adresse für CI?");
        assert!(sent.lock().is_empty());
        click_last(&mut harness, Role::Button, "Neue Adresse");
        wait_for(&mut harness, "the new address", shows_address);
        assert!(sent_to(&sent, &format!("POST {one}/token")).is_some());
        click_last(&mut harness, Role::Button, "Adresse kopieren");
        click_last(&mut harness, Role::Button, "Fertig");
        wait_for(&mut harness, "the dialog to close", |h| {
            address(h).is_none()
        });

        click_far(&mut harness, "CI löschen");
        wait_for_label(&mut harness, "CI löschen?");
        assert!(sent_to(&sent, &format!("DELETE {one}")).is_none());
        click_last(&mut harness, Role::Button, "Löschen");
        wait_for_label(&mut harness, "Dieser Server hat noch keine Webhooks.");
        assert!(sent_to(&sent, &format!("DELETE {one}")).is_some());
    }

    /// GEL-844: the server may be full although this channel has none; the
    /// dialog says so.
    #[test]
    fn a_full_server_says_why_it_takes_no_webhook() {
        let _config = TempConfig::new("server-webhooks-refused");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", _) if path == format!("/servers/{HOME}/webhooks") => {
                Some(Reply::json(json!([])))
            }
            ("POST", _) if path == format!("/channels/{ALLGEMEIN}/webhooks") => {
                Some(Reply::error(409, "webhooks_full"))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "Dieser Server hat noch keine Webhooks.");
        click_far(&mut harness, "Webhook erstellen");
        wait_for(&mut harness, "the name's field", |h| {
            h.query_all_by_label("Name")
                .any(|n| n.accesskit_node().is_focused())
        });
        harness.event(egui::Event::Text("CI".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for_text(
            &mut harness,
            "Ein Kanal hat höchstens 10 Webhooks, ein Server 50. Lösche zuerst einen.",
        );
    }

    /// "Kanal bearbeiten" lists its own channel's, and a new one posts there.
    #[test]
    fn a_channels_dialog_has_its_own_webhooks() {
        let _config = TempConfig::new("server-webhooks-channel");
        let sent: Sent = Arc::default();
        let other = "00000000-0000-4000-8000-0000000000ea";
        let webhooks = vec![
            webhook(CI, ALLGEMEIN, "CI"),
            webhook(other, SPIELE, "Spielstand"),
        ];
        let api = api(&sent, webhooks);
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut harness, "the channel", |h| {
            h.query_by_role_and_label(Role::Link, "allgemein").is_some()
        });
        harness
            .get_by_role_and_label(Role::Link, "allgemein")
            .click_secondary();
        click_last(&mut harness, Role::MenuItem, "Kanal bearbeiten");
        wait_for_label(&mut harness, &format!("CI {ABOUT}"));
        assert!(harness.query_by_label_contains("Spielstand").is_none());

        click_far(&mut harness, "Webhook erstellen");
        wait_for(&mut harness, "the webhook's dialog", |h| {
            h.query_all_by_role_and_label(Role::TextInput, "Name")
                .any(|n| n.accesskit_node().is_focused())
        });
        harness.event(egui::Event::Text("Wetter".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the address", shows_address);
        assert!(sent_to(&sent, &format!("POST /channels/{ALLGEMEIN}/webhooks")).is_some());
    }
}
