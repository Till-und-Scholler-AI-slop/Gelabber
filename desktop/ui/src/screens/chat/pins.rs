//! The pinned messages of a conversation (GEL-116; messages/PinnedMessages.tsx,
//! chat.css `.lr-pin*`): the list over the history, and "Nachricht anpinnen?".

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use egui::{Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{Attachment, Client, Message, OpState};
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use super::delete_question::{excerpt, label, message_box};
use super::file_chips::{FileChips, Purpose};
use super::mentions::Channels;
use super::pane::{self, PaneState};
use super::{search, time};
use crate::images::Images;
use crate::text::{BODY, Block, Rich, TextStyle};
use crate::theme::Theme;
use crate::widgets::{Button, Modal, announce};

const SUMMARY: TextStyle = TextStyle::new(12.0, 400.0, 1.5);
const LINE: TextStyle = TextStyle::new(14.0, 400.0, 1.5);
const HEAD: TextStyle = TextStyle::new(13.0, 400.0, 1.5);

/// The open list.
#[derive(Default)]
pub struct PinsState {
    /// Runs of blocked messages opened with "Anzeigen", by their first.
    unfolded: HashSet<Uuid>,
    /// It was drawn before: where it is scrolled to stays.
    shown: bool,
}

pub enum PinsAction {
    Close,
    Jump(Uuid),
    Unpin(Uuid),
    Reload,
}

pub struct PinsInput<'a> {
    pub client: &'a Client,
    pub channel: Uuid,
    pub names: &'a HashMap<String, String>,
    pub channels: &'a Channels,
    pub images: &'a Images,
    pub now: DateTime<Utc>,
    /// Fold the messages of people the user blocks, as the list does (#565).
    pub fold: bool,
    pub can_pin: bool,
    /// Spoilers need no click here (`Spoilers::shown`, GEL-112).
    pub spoilers_shown: bool,
}

pub fn show(
    ui: &mut Ui,
    rect: Rect,
    state: &mut PinsState,
    input: &PinsInput,
) -> Option<PinsAction> {
    let c = Theme::of(ui.ctx()).c;
    crate::gradient::paint_page(ui.painter(), rect);
    // `.lr-search-summary`: padding 10 20 0.
    let title = Block::single(ui, texts::pins_title(), SUMMARY, c.muted);
    title.paint(
        ui.painter(),
        pos2(rect.left() + 20.0, rect.top() + 10.0 + 4.0),
    );
    let back = search::back_label(ui);
    let left = rect.right() - 20.0 - back.width() - 16.0;
    let id = egui::Id::unique(("gelabber-pins-back", input.channel));
    let back = search::back_button(ui, &back, pos2(left, rect.top() + 10.0 + 13.0), id);
    let body = Rect::from_min_max(
        pos2(rect.left() + 12.0, back.rect.bottom() + 10.0),
        pos2(rect.right() - 12.0, rect.bottom()),
    );
    let action = list(ui, body, state, input);
    back.clicked().then_some(PinsAction::Close).or(action)
}

/// The pins in `body`, without the title.
pub(super) fn list(
    ui: &mut Ui,
    body: Rect,
    state: &mut PinsState,
    input: &PinsInput,
) -> Option<PinsAction> {
    let c = Theme::of(ui.ctx()).c;
    let (client, channel) = (input.client, input.channel);
    let mut action = None;
    let (pins, failed, blocked) = client.with_state(|s| {
        let pins = s.pins.get(&channel).cloned();
        let blocked: Vec<(Uuid, bool)> = pins
            .iter()
            .flat_map(|list| &list.pins)
            .map(|pin| (pin.message.id, s.blocks_user(pin.message.author.id)))
            .collect();
        let op = s.op(&format!("pins:{channel}"));
        (pins, matches!(op, Some(OpState::Failed(_))), blocked)
    });
    if pins.as_ref().is_some_and(|list| list.unseen) {
        client.mark_pins_seen(channel);
    }
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("gelabber-pins", channel))
        .auto_shrink(false);
    if !std::mem::replace(&mut state.shown, true) {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(&mut ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let Some(pins) = pins else {
            if !failed {
                line(ui, texts::pins_loading());
            } else if reload(ui, texts::pins_failed()) {
                action = Some(PinsAction::Reload);
            }
            return;
        };
        if pins.pins.is_empty() {
            line(ui, texts::pins_none());
        }
        let folds = if input.fold {
            pane::folds(blocked.into_iter(), &state.unfolded)
        } else {
            vec![None; pins.pins.len()]
        };
        let mut first = true;
        for (pin, fold) in pins.pins.iter().zip(folds) {
            let message = &pin.message;
            if folded(ui, fold, message.id, &mut state.unfolded) {
                first = true;
                continue;
            }
            if !std::mem::replace(&mut first, false) {
                let (rule, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                crate::widgets::rule_h(ui.painter(), c.border, rule.x_range(), rule.top());
            }
            let pressed = ui.push_id(message.id, |ui| row(ui, message, input)).inner;
            action = pressed.or(action.take());
        }
    });
    action
}

/// Whether `message` is in a folded run: its first row is the line that says
/// so, with "Anzeigen".
pub(super) fn folded(
    ui: &mut Ui,
    fold: Option<pane::Fold>,
    message: Uuid,
    unfolded: &mut HashSet<Uuid>,
) -> bool {
    if let Some(pane::Fold::First(count)) = fold {
        let size = vec2(ui.available_width(), pane::FOLD + 8.0);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        if pane::paint_fold(ui, row.min + vec2(12.0, 4.0), count).clicked() {
            unfolded.insert(message);
        }
    }
    fold.is_some()
}

/// What failed, over "Erneut laden": whether that was pressed.
pub(super) fn reload(ui: &mut Ui, text: &str) -> bool {
    line(ui, text);
    ui.add(Button::new(texts::list_reload()).small()).clicked()
}

/// `<p>` lines: padding 6 8.
pub(super) fn line(ui: &mut Ui, text: &str) {
    let c = Theme::of(ui.ctx()).c;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| label(ui, text, LINE, c.muted));
}

/// `.lr-pin`: who and when, the excerpt, the files, then the buttons.
fn row(ui: &mut Ui, message: &Message, input: &PinsInput) -> Option<PinsAction> {
    let c = Theme::of(ui.ctx()).c;
    let mut action = None;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            let who = Rich::new(HEAD).push(message.author.shown_name(), HEAD.weight(700.0), c.text);
            let who = crate::bot_label::push(ui, who, message.author.kind())
                .push(
                    &format!("  {}", time::format_when(message.created_at, input.now)),
                    TextStyle::new(11.0, 400.0, 1.5),
                    c.muted,
                )
                .wrap(ui.available_width())
                .layout(ui);
            let response = crate::text::show(ui, &who);
            announce(&response, egui::Role::Label, &who.visible_text());
            let text = excerpt(message, input.names, input.channels);
            if !text.is_empty() {
                label(ui, &text, HEAD, c.text);
            }
            // A voice message is named by its excerpt already.
            let files: Vec<&Attachment> = message
                .attachments
                .iter()
                .filter(|f| f.voice.is_none())
                .collect();
            if !files.is_empty() {
                let width = ui.available_width();
                // "Springen" leads to where a spoiler can be revealed.
                let spoilers_shown = input.spoilers_shown;
                let purpose = Purpose::Show { spoilers_shown };
                let chips = FileChips::layout(ui, files, purpose, width);
                ui.add_space(4.0);
                let (area, _) = ui.allocate_exact_size(vec2(width, chips.height()), Sense::hover());
                chips.paint(ui, input.images, area.min);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add(Button::new(texts::pane_jump()).small()).clicked() {
                    action = Some(PinsAction::Jump(message.id));
                }
                let unpin = Button::new(texts::pins_unpin()).small().ghost();
                if input.can_pin && ui.add(unpin).clicked() {
                    action = Some(PinsAction::Unpin(message.id));
                }
            });
        });
    action
}

/// Asks about `pane.confirm_pin`: which message, and who then finds it.
pub(super) fn question(
    ctx: &egui::Context,
    client: &Client,
    pane: &mut PaneState,
    channel: Uuid,
    names: &HashMap<String, String>,
    channels: &Channels,
) {
    let Some(id) = pane.confirm_pin else {
        return;
    };
    let Some(message) = client.with_state(|s| s.find_message(id).cloned()) else {
        pane.confirm_pin = None;
        return;
    };
    let now = client.http().server_now();
    let mut confirm = false;
    let mut cancel = false;
    let output = Modal::new(("pin", id), texts::pins_question_title()).show(
        ctx,
        |ui| {
            let c = Theme::of(ui.ctx()).c;
            ui.spacing_mut().item_spacing.y = 10.0;
            message_box(ui, &message, &excerpt(&message, names, channels), now);
            label(ui, texts::pins_question(), BODY, c.muted);
        },
        Some(&mut |ui: &mut Ui| {
            confirm |= ui.add(Button::new(texts::pins_pin()).primary()).clicked();
            cancel |= ui.add(Button::new(common::cancel())).clicked();
        }),
    );
    if confirm {
        client.set_pin(channel, id, true);
    }
    if confirm || cancel || output.close_requested {
        pane.confirm_pin = None;
    }
}
