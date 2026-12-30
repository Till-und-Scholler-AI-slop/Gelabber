use super::actions::{here, jump_to, react};
use super::{
    ChatState, Conversation, alt_text, attachments, emoji, emoji_usage, mentions,
    own_emoji::OwnEmoji, row, text_file, time_dialog, time_dialog::TimeOutcome,
};
use crate::app::AppCtx;
use crate::text::BODY;
use crate::theme::Theme;
use egui::{Ui, vec2};
use gelabber_client::same_reaction;
use gelabber_i18n::chat as texts;
use std::collections::HashMap;
use uuid::Uuid;

/// The menu of a row, the pickers and the delete confirmation.
pub(super) fn overlays(
    ui: &mut Ui,
    app: &mut AppCtx,
    conv: &Conversation,
    chat: &mut ChatState,
    me: Uuid,
    names: &HashMap<String, String>,
    channels: &mentions::Channels,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ctx = ui.ctx().clone();
    let client = app.client;
    let channel = conv.channel;
    let now_t = ui.input(|i| i.time);
    let pane = chat.panes.entry(channel).or_default();

    // A role's card (GEL-107): its name in its colour and how many members
    // of the server hold it.
    if let Some((role, anchor)) = pane.role_card {
        let card = conv.server.and_then(|server| {
            client.with_state(|s| {
                let detail = s.detail(server)?;
                let r = detail.role(role)?;
                let holders = detail
                    .members
                    .iter()
                    .filter(|m| m.role_ids.contains(&role))
                    .count();
                Some((r.name.clone(), r.color, holders as u64))
            })
        });
        let open = card.and_then(|(name, color, holders)| {
            crate::widgets::Popover::new(("role-card", role), anchor)
                .padding(12.0)
                .min_width(160.0)
                .show(&ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    let tint = theme.role_name(color);
                    let style = BODY.weight(600.0);
                    let response = crate::text::label(ui, &name, style, tint.unwrap_or(c.text));
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
                    let count = texts::mention_role_members(holders);
                    crate::text::label(ui, &count, crate::text::META, c.muted)
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &count));
                })
        });
        if open.is_none() {
            pane.role_card = None;
        }
    }

    super::message_menu::show(ui, app, conv, chat, me, names, channels);
    super::poll_dialogs::show(&ctx, client, app.images, chat, channel);
    super::forward::show(&ctx, app, &mut chat.forward);
    let pane = chat.panes.entry(channel).or_default();

    super::delete_question::show(&ctx, client, pane, names, channels);

    let own = OwnEmoji {
        list: &conv.emoji,
        images: app.images,
    };
    super::reaction_dialog::show(&ctx, client, conv, pane, &mut chat.requests, me, own, now_t);
    // The reaction picker.
    if let Some((id, mut state)) = pane.picker.take() {
        let given = client.with_state(|s| {
            let message = s.find_message(id)?;
            let votes = super::reactions::votes(&pane.intents, id);
            let shown = super::reactions::displayed(&message.reactions, me, &votes, &conv.emoji);
            Some(super::reactions::given_by(&shown, me))
        });
        let given = given.unwrap_or_default();
        let title = texts::reactions_pick();
        let event = emoji::show(&ctx, ("reaction", id), title, me, own, &given, &mut state);
        // With Shift the picker stays for the next reaction.
        let mut stays = event.is_none();
        if let Some(emoji::PickerEvent::Picked { emoji, keep_open }) = event {
            let add = !given.iter().any(|g| same_reaction(g, &emoji));
            react(&ctx, client, pane, me, id, &emoji, add, now_t);
            stays = keep_open;
        }
        if stays {
            pane.picker = Some((id, state));
        }
    }
    super::tray::show(ui, app, chat, channel, me, own);
    // The message editor's emoji picker.
    let pane = chat.panes.entry(channel).or_default();
    if pane.edit_ui.emoji_open {
        let event = match &pane.editing {
            Some((id, _)) => emoji::show(
                &ctx,
                ("edit", *id),
                texts::composer_insert_emoji(),
                me,
                own,
                &[],
                &mut chat.picker,
            ),
            // The edit closed under it.
            None => Some(emoji::PickerEvent::Closed),
        };
        let mut stays = event.is_none();
        if let Some(emoji::PickerEvent::Picked { emoji, keep_open }) = event {
            emoji_usage::record(&ctx, me, &emoji, emoji_usage::Use::Insert);
            if let Some((_, draft)) = pane.editing.as_mut() {
                pane.edit_ui.insert(draft, &emoji);
            }
            // With Shift the picker stays for the next emoji.
            stays = keep_open;
        }
        if !stays {
            pane.edit_ui.emoji_open = false;
            chat.picker = Default::default();
        }
    }
    // A text file or a picture shown large.
    let pane = chat.panes.entry(channel).or_default();
    text_file::show(&ctx, app, &mut pane.text_view);
    if let Some(from) = attachments::show_lightbox(&ctx, app, &mut pane.lightbox) {
        let place = here(chat, channel, now_t);
        jump_to(chat, client, channel, from.message, Some(place));
    }
    // An alt text being written for one of my sent pictures (#575), or a
    // composer file being edited (GEL-307).
    let pane = chat.panes.entry(channel).or_default();
    // A save in flight keeps the dialog open: it closes once the server took
    // the text, and stays with the text (and a toast) when it did not.
    if let Some(dialog) = pane.alt.as_mut()
        && let alt_text::AltTarget::Sent { message, .. } = &dialog.target
        && dialog.saving
    {
        let op = format!("alt:{message}");
        match client.with_state(|s| s.op(&op).cloned()) {
            Some(gelabber_client::OpState::Pending) => {}
            Some(gelabber_client::OpState::Failed(_)) => {
                dialog.saving = false;
                client.clear_op(op);
            }
            _ => {
                pane.alt = None;
                client.clear_op(op);
            }
        }
    }
    if let Some(dialog) = pane.alt.as_mut() {
        match alt_text::show(&ctx, dialog) {
            alt_text::AltOutcome::Open => {}
            alt_text::AltOutcome::Close => pane.alt = None,
            alt_text::AltOutcome::Save { .. } if dialog.saving => {}
            alt_text::AltOutcome::Save { text, .. } => {
                if let alt_text::AltTarget::Sent {
                    message,
                    attachment,
                } = &dialog.target
                {
                    let text = alt_text::normalised(&text).unwrap_or_default();
                    client.edit_alt_text(*message, *attachment, &text);
                    dialog.saving = true;
                } else {
                    pane.alt = None;
                }
            }
        }
    }
    if let Some(composer) = chat.composers.get_mut(&channel)
        && let Some(dialog) = composer.alt.as_mut()
    {
        match alt_text::show(&ctx, dialog) {
            alt_text::AltOutcome::Open => {}
            alt_text::AltOutcome::Close => composer.alt = None,
            alt_text::AltOutcome::Save {
                name,
                text,
                spoiler,
            } => {
                if let alt_text::AltTarget::Composer(i) = dialog.target
                    && let Some(file) = composer.files.get_mut(i)
                {
                    file.filename = name;
                    file.description = alt_text::normalised(&text);
                    file.spoiler = spoiler;
                }
                composer.alt = None;
            }
        }
    }
    // The time to insert into the composer's draft or the open editor's.
    if let Some(composer) = chat.composers.get_mut(&channel)
        && let Some(dialog) = composer.time.as_mut()
    {
        match time_dialog::show(&ctx, dialog) {
            TimeOutcome::Open => {}
            TimeOutcome::Close => {
                composer.time = None;
                composer.focus = true;
            }
            TimeOutcome::Insert(token) => {
                composer.insert_time(&token);
                client.typing_input(channel, &composer.draft);
            }
        }
    }
    let pane = chat.panes.entry(channel).or_default();
    if let Some((id, draft)) = pane.editing.as_mut()
        && let Some(dialog) = pane.edit_ui.time.as_mut()
    {
        match time_dialog::show(&ctx, dialog) {
            TimeOutcome::Open => {}
            TimeOutcome::Close => {
                pane.edit_ui.time = None;
                ctx.memory_mut(|m| m.request_focus(row::editor_id(*id)));
            }
            TimeOutcome::Insert(token) => pane.edit_ui.insert_time(draft, &token),
        }
    }
    // My optimistic votes end once the server agrees, or after a while.
    let pane = chat.panes.entry(channel).or_default();
    // A refused vote ends at once: the toast says so, the chip goes back.
    let failures = &mut pane.intent_failures;
    pane.intents.retain(|(id, emoji), (add, since)| {
        let (settled, failed) = client.with_state(|s| {
            (
                s.find_message(*id)
                    .is_some_and(|m| m.reacted(emoji, me) == *add),
                s.failures(&format!("react:{id}")),
            )
        });
        let refused = *failures.entry(*id).or_insert(failed) != failed;
        !settled && !refused && now_t - *since < 8.0
    });
    failures.retain(|id, _| pane.intents.keys().any(|(i, _)| i == id));
}

/// The message's text as its author typed it: a poll's question, a line of
/// the server's as it reads.
pub(super) fn written(message: &gelabber_client::Message, conv: &Conversation) -> String {
    if message.system.is_some() {
        super::system::text(message)
    } else if message.is_plain() {
        message.content.clone()
    } else {
        mentions::copied(&message.content, &conv.members)
    }
}
