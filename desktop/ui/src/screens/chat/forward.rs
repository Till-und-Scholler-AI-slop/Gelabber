//! "Nachricht weiterleiten" (GEL-151; components/ForwardDialog.tsx): up to
//! five conversations the user writes in, with a comment that follows the
//! message as one of its own.

use std::cmp::Reverse;
use std::collections::HashMap;

use egui::{Context, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::store::SendStage;
use gelabber_client::{
    ApiError, AuthorKind, Badge, ChannelKind, Client, ForwardTarget, Message, OpState, Permission,
    State, Timestamp,
};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::{clipboard, composer, mentions, poll};
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::Icon;
use crate::images::Images;
use crate::rules;
use crate::screens::settings::controls::{self, TextareaExtras};
use crate::screens::shell::common::line;
use crate::screens::shell::overlays::picker::{self, PickerState, Row};
use crate::screens::shell::overlays::switcher::{self, Entry, Target};
use crate::text::{self, TextStyle};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, IconButton, Modal, announce};

/// Conversations one message goes to at a time; `texts::forward_limit`
/// names it.
const TARGETS_MAX: usize = 5;
/// The comment and "Senden" stay in view under the list.
const LIST_MAX: f32 = 260.0;
const GAP: f32 = 12.0;
const CHIP: f32 = 28.0;

pub struct ForwardDialog {
    message: Uuid,
    /// The message's own address.
    path: String,
    author: String,
    kind: AuthorKind,
    excerpt: String,
    /// It has files: a target has to take them.
    files: bool,
    /// Nothing but text goes into a message request.
    text_only: bool,
    picker: PickerState,
    /// Server details were asked for once.
    loading: bool,
    chosen: Vec<Chosen>,
    comment: String,
    sending: bool,
    /// Closed while it was sending: a toast says what failed.
    closed: bool,
}

/// A chosen conversation; gone from the list once everything is there.
struct Chosen {
    to: ForwardTarget,
    name: String,
    /// What the last try failed at.
    failure: Option<String>,
}

/// The dialog, while there is one.
pub(super) fn show(ctx: &Context, app: &mut AppCtx, open: &mut Option<ForwardDialog>) {
    let Some(dialog) = open else { return };
    let sent = dialog.sending && {
        dialog.settle(app.client);
        dialog.chosen.is_empty()
    };
    if sent {
        app.toasts.notify(texts::forward_done());
        *open = None;
    } else if dialog.closed {
        if !dialog.sending {
            for failure in dialog.chosen.iter().filter_map(|c| c.failure.as_deref()) {
                app.toasts.error(failure);
            }
            *open = None;
        }
    } else if !dialog.show(ctx, app) {
        dialog.closed = true;
    }
}

/// How far a conversation's sends are.
enum Outcome {
    Pending,
    Done,
    Failed {
        error: ApiError,
        forwarded: bool,
    },
    /// Signed out meanwhile: nobody knows.
    Lost,
}

fn outcome(s: &State, to: &ForwardTarget) -> Outcome {
    let (forward, comment) = (s.op(&to.forward_op()), s.op(&to.comment_op()));
    let forwarded = forward == Some(&OpState::Done);
    match (forward, comment) {
        (Some(OpState::Pending), _) | (_, Some(OpState::Pending)) => Outcome::Pending,
        (Some(OpState::Failed(error)), _) | (_, Some(OpState::Failed(error))) => Outcome::Failed {
            error: error.clone(),
            forwarded,
        },
        _ if forwarded => Outcome::Done,
        _ => Outcome::Lost,
    }
}

impl ForwardDialog {
    pub(super) fn new(
        message: &Message,
        path: String,
        names: &HashMap<String, String>,
        channels: &mentions::Channels,
    ) -> Self {
        let mut excerpt = poll::one_line(message, names, channels);
        if excerpt.trim().is_empty() {
            excerpt = if message.gif.is_some() {
                "GIF".into()
            } else {
                let files = message.attachments.iter().map(|file| match &file.voice {
                    _ if file.spoiler => texts::attachment_spoiler().to_owned(),
                    Some(voice) => voice.name(),
                    None => file.filename.clone(),
                });
                files.collect::<Vec<_>>().join(", ")
            };
        }
        let files = !message.attachments.is_empty();
        Self {
            message: message.id,
            path,
            author: message.author.shown_name().to_owned(),
            kind: message.author.kind(),
            excerpt,
            files,
            text_only: !files && message.gif.is_none(),
            picker: PickerState::with_list_max(LIST_MAX),
            loading: false,
            chosen: Vec::new(),
            comment: String::new(),
            sending: false,
            closed: false,
        }
    }

    /// Takes up what went through or failed since the last frame.
    fn settle(&mut self, client: &Client) {
        let mut sending = false;
        self.chosen.retain_mut(|row| {
            match client.with_state(|s| outcome(s, &row.to)) {
                Outcome::Done => return false,
                Outcome::Pending => sending = true,
                Outcome::Failed { error, forwarded } => {
                    let name = &row.name;
                    row.failure.get_or_insert_with(|| {
                        let now = chrono::Utc::now();
                        let why = rules::send_failure(SendStage::Bind, &error, false, now).text;
                        if forwarded {
                            texts::forward_comment_failed(name, &why)
                        } else {
                            format!("{name}: {why}")
                        }
                    });
                }
                Outcome::Lost => {}
            }
            true
        });
        self.sending = sending;
    }

    fn send(&mut self, client: &Client) {
        for row in &mut self.chosen {
            row.failure = None;
        }
        let targets = self.chosen.iter().map(|row| row.to).collect();
        client.forward_message(self.message, targets, &self.comment);
        self.sending = true;
    }

    /// False once it is closed.
    fn show(&mut self, ctx: &Context, app: &mut AppCtx) -> bool {
        let client = app.client;
        let now = client.http().server_now();
        let (conversations, missing) =
            client.with_state(|s| conversations(s, self.files, self.text_only, now));
        if !self.loading {
            self.loading = true;
            for server in missing {
                client.refresh_server(server);
            }
        }
        let theme = Theme::of(ctx);
        let found = switcher::rank(conversations, &self.picker.query);
        let full = self.chosen.len() >= TARGETS_MAX;
        let (ids, rows): (Vec<Uuid>, Vec<Row>) = found
            .iter()
            .filter_map(|entry| {
                let channel = entry.target.conversation()?;
                let checked = self.chosen.iter().any(|row| row.to.channel == channel);
                let row = Row {
                    checked: Some(checked),
                    disabled: full && !checked,
                    ..switcher::row_of(entry, &theme)
                };
                Some((channel, row))
            })
            .unzip();

        let refused = Some(self.comment.trim())
            .filter(|comment| !comment.is_empty())
            .and_then(composer::validate_content)
            .map(|code| rules::field_message("content", code));
        let ready = !self.chosen.is_empty() && refused.is_none();
        let sending = self.sending;
        let (mut copy, mut send) = (false, false);
        let mut picked = None;
        let output = Modal::new("forward", texts::forward_title())
            .dirty(!sending && !self.comment.trim().is_empty())
            .show(
                ctx,
                |ui| picked = self.form(ui, app.images, &rows, refused.as_deref()),
                Some(&mut |ui: &mut Ui| {
                    let label = texts::composer_notifies_send();
                    let button = Button::new(label)
                        .primary()
                        .disabled(!ready)
                        .pending(sending.then_some(texts::row_sending()));
                    send |= ui.add(button).clicked() && !sending;
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let link = Button::new(texts::place_link_copy())
                            .ghost()
                            .icon(Icon::Link);
                        copy |= ui.add(link).clicked();
                    });
                }),
            );
        if let Some(i) = picked {
            self.toggle(ids[i], &rows[i].label);
        }
        if copy {
            clipboard::copy_place_link(ctx, &client.http().url(&self.path), app.toasts);
        }
        if send {
            self.send(client);
        }
        !output.close_requested
    }

    fn toggle(&mut self, channel: Uuid, name: &str) {
        if let Some(at) = self.chosen.iter().position(|c| c.to.channel == channel) {
            self.chosen.remove(at);
            return;
        }
        self.chosen.push(Chosen {
            to: ForwardTarget::new(channel),
            name: name.to_owned(),
            failure: None,
        });
        // On to the next name.
        if !self.picker.query.is_empty() {
            self.picker = PickerState::with_list_max(LIST_MAX);
        }
    }

    /// Draws the body; the row picked in the list.
    fn form(
        &mut self,
        ui: &mut Ui,
        images: &Images,
        rows: &[Row],
        refused: Option<&str>,
    ) -> Option<usize> {
        let c = Theme::of(ui.ctx()).c;
        ui.spacing_mut().item_spacing.y = 0.0;

        let width = ui.available_width();
        let who = line(ui, &self.author, text::UI.weight(600.0), c.text, width);
        let bot = BotLabel::of(ui, self.kind);
        let end = who.width() + bot_label::width(bot.as_ref());
        let room = (width - end - 6.0).max(0.0);
        let what = line(ui, &self.excerpt, text::UI, c.muted, room);
        let (quote, response) = ui.allocate_exact_size(vec2(width, who.height()), Sense::hover());
        who.paint(ui.painter(), quote.min);
        if let Some(bot) = &bot {
            bot.paint(ui, quote.min + vec2(who.width(), who.height() / 2.0));
        }
        what.paint(ui.painter(), quote.min + vec2(end + 6.0, 0.0));
        let author = bot_label::spoken(&self.author, self.kind);
        let said = format!("{author} {}", self.excerpt);
        announce(&response, egui::Role::Label, &said);

        ui.add_space(GAP);
        let query = self.picker.query.trim();
        let empty = if query.is_empty() {
            texts::forward_none().to_owned()
        } else {
            texts::forward_empty(query)
        };
        let picked = picker::show(
            ui,
            images,
            "forward",
            &mut self.picker,
            texts::forward_search(),
            texts::forward_search_placeholder(),
            rows,
            &empty,
            self.sending,
        );

        if !self.chosen.is_empty() {
            ui.add_space(GAP);
            self.chips(ui);
        }
        if self.chosen.len() >= TARGETS_MAX {
            ui.add_space(space::S1_5);
            let limit = texts::forward_limit();
            let hint = text::label(ui, limit, text::META, c.muted);
            announce(&hint, egui::Role::Status, limit);
        }

        ui.add_space(GAP);
        text::label(ui, texts::forward_comment(), text::UI, c.text);
        ui.add_space(space::S1_5);
        controls::textarea_with(
            ui,
            "forward-comment",
            texts::forward_comment(),
            &mut self.comment,
            60.0,
            refused.is_some(),
            TextareaExtras {
                read_only: self.sending,
                ..TextareaExtras::default()
            },
        );
        let failures = self.chosen.iter().filter_map(|row| row.failure.as_deref());
        for problem in refused.into_iter().chain(failures) {
            ui.add_space(space::S1_5);
            let response = text::label(ui, problem, text::META, c.danger);
            announce(&response, egui::Role::Alert, problem);
        }
        picked
    }

    /// The chosen conversations, in sight also while the search shows
    /// others: each with a button that takes it back.
    fn chips(&mut self, ui: &mut Ui) {
        const NAME: TextStyle = text::UI;
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let left = ui.cursor().min;
        let width = ui.available_width();
        let mut at = left;
        let mut dropped = None;
        for (i, row) in self.chosen.iter().enumerate() {
            let name = line(ui, &row.name, NAME, c.text, width - 10.0 - CHIP);
            let w = 10.0 + name.width() + CHIP;
            if at.x > left.x && at.x + w > left.x + width {
                at = pos2(left.x, at.y + CHIP + 6.0);
            }
            let chip = Rect::from_min_size(at, vec2(w, CHIP));
            ui.painter()
                .rect_filled(chip, corner(CHIP / 2.0), c.selected);
            let text = pos2(chip.left() + 10.0, chip.center().y - name.height() / 2.0);
            name.paint(ui.painter(), text);
            let close = Rect::from_min_max(pos2(chip.right() - CHIP, chip.top()), chip.max);
            let label = texts::forward_drop(&row.name);
            let close = IconButton::new(Icon::Close, &label)
                .icon_size(13.0)
                .plain()
                .disabled(self.sending)
                .at(close);
            if ui.add(close).clicked() {
                dropped = Some(i);
            }
            at.x = chip.right() + 6.0;
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(left, pos2(left.x + width, at.y + CHIP)));
        if let Some(i) = dropped {
            self.chosen.remove(i);
        }
    }
}

/// The conversations the user writes in, and sends files in if `files`, the
/// one with the newest message first; also the servers whose details are
/// missing.
pub(crate) fn conversations(
    s: &State,
    files: bool,
    text_only: bool,
    now: Timestamp,
) -> (Vec<Entry>, Vec<Uuid>) {
    let me = s.me().map(|me| me.id).unwrap_or_default();
    let writes = |entry: &Entry| match entry.target {
        Target::Server(_) | Target::Person(_) | Target::Setting(_) | Target::MarkEverythingRead => {
            false
        }
        Target::Dm(id) => {
            s.group(id).is_some()
                || s.dm(id).is_some_and(|dm| {
                    let asked = dm.request.as_ref();
                    !dm.blocked
                        && !dm.peer.deleted
                        && asked.is_none_or(|r| !r.incoming && r.remaining > 0 && text_only)
                })
        }
        Target::Channel(server, id) => s.detail(server).is_some_and(|detail| {
            let can = |permission| detail.server.can(permission);
            let kind = detail.channels.iter().find(|c| c.id == id).map(|c| c.kind);
            let talks = match kind {
                Some(ChannelKind::Text) => detail.talks_in(id, me).talks(),
                // Its list is about speaking (GEL-92).
                Some(ChannelKind::Voice) => true,
                // A forum takes posts, which have a title. A followed post is
                // not offered, as on the web: nothing here says whether it is
                // closed.
                _ => false,
            };
            talks
                && can(Permission::SendMessages)
                && (!files || can(Permission::SendFiles))
                && detail.server.hold(now).is_none()
                && !s.previewing(server)
        }),
    };
    let (mut entries, missing) = switcher::entries_of(s, None, now);
    entries.retain(writes);
    for entry in &mut entries {
        // Unread ones do not lead here.
        entry.badge = Badge::default();
    }
    let latest = |id| s.read.get(&id).and_then(|read| read.latest_order);
    entries.sort_by_key(|entry| Reverse(entry.target.conversation().and_then(latest)));
    (entries, missing)
}
