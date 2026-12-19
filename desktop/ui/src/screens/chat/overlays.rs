use super::actions::{here, jump_to, message_path, open_message_link, react};
use super::{
    ChatState, Conversation, alt_text, attachments, clipboard, emoji, emoji_usage, gif, mentions,
    own_emoji, own_emoji::OwnEmoji, row, text_file, time_dialog, time_dialog::TimeOutcome,
};
use crate::app::AppCtx;
use crate::screens::shell::row_menu;
use crate::text::{Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::Button;
use egui::{Rect, Ui, pos2, vec2};
use gelabber_client::{Attachment, BookmarkChange, same_reaction};
use gelabber_i18n::{chat as texts, common};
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
                .min_width(160.0)
                .show(&ctx, |ui| {
                    // `.lr-role-card__name`, in the role's colour or with
                    // its dot; `__count` 2px under it.
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    let tint = theme.role_name(color);
                    let style = TextStyle::new(14.0, 600.0, 1.5);
                    let title = Block::single(ui, &name, style, tint.unwrap_or(c.text));
                    let dot = if tint.is_none() { 6.0 + 8.0 } else { 0.0 };
                    let size = vec2(title.width() + dot, title.height());
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                    title.paint(ui.painter(), rect.min);
                    if tint.is_none() {
                        let center = pos2(
                            rect.left() + title.width() + 6.0 + 4.0,
                            rect.top() + style.line_px() / 2.0,
                        );
                        let painter = ui.painter();
                        crate::screens::shell::common::role_name_dot(
                            painter, &theme, center, color,
                        );
                    }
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

    // A moderator's menu of one emoji's reactions (GEL-149): all of them,
    // then each person's.
    if let Some((id, emoji, anchor)) = pane.reaction_menu.clone() {
        let users = client.with_state(|s| {
            let message = s.messages(channel)?.get(id)?;
            super::reactions::displayed(&message.reactions, me, &[], &conv.emoji)
                .into_iter()
                .find(|r| r.emoji == emoji)
                .map(|r| r.users)
        });
        let name_of = |user: Uuid| {
            conv.members
                .iter()
                .find(|m| m.id == user && m.is_person())
                .map(|m| m.name.clone())
        };
        let mut chosen: Option<Option<Uuid>> = None;
        let mut view = false;
        let open = users.and_then(|users| {
            crate::widgets::Popover::new(("reaction-menu", id, &emoji), anchor)
                .min_width(220.0)
                .show(&ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let smile = Some(crate::icons::Icon::Smile);
                    view =
                        crate::widgets::menu_item(ui, smile, texts::menu_view_reactions(), false)
                            .clicked();
                    let all =
                        texts::reactions_remove_all(&own_emoji::in_words(&emoji, &conv.emoji));
                    if crate::widgets::menu_item(ui, Some(crate::icons::Icon::Trash), &all, true)
                        .clicked()
                    {
                        chosen = Some(None);
                    }
                    ui.add_space(4.0);
                    let (line, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
                    crate::widgets::rule_h(ui.painter(), c.border, line.x_range(), line.top());
                    ui.add_space(4.0);
                    for user in users {
                        let name = match super::reactions::reactor_names(&[user], name_of, me) {
                            name if name.is_empty() => texts::mention_unknown().to_owned(),
                            name => name,
                        };
                        if reactor_row(ui, &name) {
                            chosen = Some(Some(user));
                        }
                    }
                })
        });
        if open.is_none() {
            pane.reaction_menu = None;
        }
        if view {
            pane.reaction_menu = None;
            pane.reactors = Some((id, emoji.clone()));
        }
        if let Some(user) = chosen {
            pane.reaction_menu = None;
            client.remove_reactions(id, &emoji, user);
        }
    }

    // Message menu: quick reactions, what was clicked, reply, edit, copy,
    // report, delete.
    if pane.menu.is_none() {
        pane.menu_target = Default::default();
    }
    if let Some((id, anchor)) = pane.menu {
        let message = client.with_state(|s| s.messages(channel).and_then(|h| h.get(id).cloned()));
        let Some(message) = message else {
            pane.menu = None;
            return;
        };
        let mine = message.author.id == me;
        let can_react = conv.can_react;
        let can_edit = mine && conv.can_send && message.text_editable();
        let blocked = matches!(conv.closed, Some(super::Closed::Blocked(_)));
        let can_forward =
            client.http().message_forwards() && !message.is_plain() && !conv.preview && !blocked;
        let can_delete = (mine || conv.can_moderate) && !conv.preview;
        // Whether it is pinned, where this account may change that; a line
        // the server wrote is not offered.
        let pinned = if conv.can_pin {
            client
                .with_state(|s| s.pins.get(&channel).map(|pins| pins.holds(id)))
                .filter(|pinned| *pinned || message.system.is_none())
        } else {
            None
        };
        let saved = client
            .with_state(|s| {
                s.bookmarks.as_ref()?;
                Some(match s.bookmark(id) {
                    None => Saved::No,
                    Some(mark) if mark.remind_at.is_none() => Saved::Bookmark,
                    Some(_) => Saved::Reminder,
                })
            })
            .filter(|_| message.system.is_none() && !conv.preview);
        let can_report = !mine && !conv.preview;
        // To the server's moderators: server channels only (GEL-136).
        let can_flag = can_report && conv.server.is_some();
        // A former member's account (GEL-121): one whose messages stay
        // after they left or were removed, and who could come back.
        let ban_server = conv.server.filter(|server| {
            conv.can_ban
                && !mine
                && !message.author.id.is_nil()
                && client.with_state(|s| {
                    s.detail(*server)
                        .is_some_and(|d| !d.members.iter().any(|m| m.user_id == message.author.id))
                })
        });
        let shown = super::reactions::displayed(
            &message.reactions,
            me,
            &super::reactions::votes(&pane.intents, id),
            &conv.emoji,
        );
        let reacted = super::reactions::given_by(&shown, me);
        let target = pane.menu_target.clone();
        let entries = menu_entries(
            &target,
            MenuRights {
                reply: conv.can_send,
                forward: can_forward,
                edit: can_edit,
                reactions: !shown.is_empty(),
                text: !message.content.is_empty(),
                report: can_report,
                flag: can_flag,
                ban: ban_server.is_some(),
                delete: can_delete,
                pinned,
                saved,
                mark_unread: !conv.preview,
            },
        );
        let mut chosen: Option<MenuChoice> = None;
        let quick = if can_react { QUICK.len() + 1 } else { 0 };
        let items: Vec<usize> = (0..quick + entries.len()).collect();
        row_menu::walk(ui, 0, &items);
        let open = crate::widgets::Popover::new(("message-menu", id), anchor)
            .takes_focus(pane.menu_opener.is_some())
            .align_end()
            .min_width(if can_react { 280.0 } else { 220.0 })
            .show(&ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                if can_react {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(280.0, 2.0 + 36.0 + 8.0), egui::Sense::hover());
                    let mut x = row.left() + 2.0;
                    for (i, emoji) in QUICK.into_iter().enumerate() {
                        let r = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(36.0, 36.0));
                        let resp = ui.interact(r, row_menu::item_id(0, i), egui::Sense::click());
                        let given = reacted.iter().any(|e| e == emoji);
                        let fill = if given {
                            c.selected
                        } else if resp.hovered() {
                            c.hover
                        } else {
                            c.surface
                        };
                        ui.painter().circle_filled(r.center(), 18.0, fill);
                        if given {
                            ui.painter().circle_stroke(
                                r.center(),
                                17.5,
                                egui::Stroke::new(1.0, c.accent),
                            );
                        }
                        let glyph =
                            Block::single(ui, emoji, TextStyle::new(18.0, 400.0, 1.5), c.text);
                        glyph.paint(ui.painter(), r.center() - glyph.size() / 2.0);
                        let label = if given {
                            texts::menu_remove_reaction(emoji)
                        } else {
                            texts::menu_react_with(emoji)
                        };
                        menu_focus(ui, &resp, &label, 18.0);
                        crate::widgets::Tooltip::new(&label)
                            .on_hover(&resp, crate::widgets::tooltip::Side::Above);
                        if resp.clicked() {
                            chosen = Some(MenuChoice::React(emoji.to_owned(), !given));
                        }
                        x += 40.0;
                    }
                    let r = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(36.0, 36.0));
                    let more = row_menu::item_id(0, QUICK.len());
                    let resp = ui.interact(r, more, egui::Sense::click());
                    ui.painter().circle_filled(
                        r.center(),
                        18.0,
                        if resp.hovered() { c.hover } else { c.surface },
                    );
                    crate::icons::paint_centered(
                        ui.painter(),
                        crate::icons::Icon::Plus,
                        r,
                        18.0,
                        if resp.hovered() { c.text } else { c.muted },
                    );
                    menu_focus(ui, &resp, texts::menu_other_reaction(), 18.0);
                    crate::widgets::Tooltip::new(texts::menu_other_reaction())
                        .on_hover(&resp, crate::widgets::tooltip::Side::Above);
                    if resp.clicked() {
                        chosen = Some(MenuChoice::Picker);
                    }
                    crate::widgets::rule_h(
                        ui.painter(),
                        c.border,
                        row.left()..=row.left() + 280.0,
                        row.bottom() - 1.0,
                    );
                    ui.add_space(4.0);
                }
                let mut after_target = false;
                for (i, entry) in entries.into_iter().enumerate() {
                    if entry == MenuEntry::Delete || (after_target && !entry.of_target()) {
                        ui.add_space(4.0);
                        let (line, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 1.0),
                            egui::Sense::hover(),
                        );
                        crate::widgets::rule_h(ui.painter(), c.border, line.x_range(), line.top());
                        ui.add_space(4.0);
                    }
                    after_target = entry.of_target();
                    let (icon, label) = entry.look(target.file.as_deref());
                    let item = row_menu::item_id(0, quick + i);
                    if menu_row(ui, item, icon, label, entry == MenuEntry::Delete) {
                        chosen = Some(MenuChoice::Entry(entry));
                    }
                }
            });
        if (open.is_none() || chosen.is_some())
            && let Some(opener) = pane.menu_opener.take()
        {
            // Not after a click elsewhere, which puts the focus itself.
            if chosen.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                ctx.memory_mut(|m| m.request_focus(opener));
                crate::widgets::opener::opened_from(&ctx, opener);
            }
        }
        if open.is_none() {
            pane.menu = None;
        }
        if let Some(choice) = chosen {
            pane.menu = None;
            match choice {
                MenuChoice::React(emoji, add) => {
                    react(&ctx, client, pane, me, id, &emoji, add, now_t);
                }
                MenuChoice::Picker => pane.picker = Some(id),
                MenuChoice::Entry(MenuEntry::CopySelection) => {
                    if let Some(text) = &target.selection {
                        clipboard::copy_message(&ctx, text, app.toasts);
                    }
                }
                MenuChoice::Entry(MenuEntry::CopyImage) => {
                    if let Some(file) = &target.file {
                        let url = attachments::attachment_url(file.id);
                        clipboard::copy_image(&ctx, client, &url);
                    }
                }
                MenuChoice::Entry(MenuEntry::CopyFileLink) => {
                    if let Some(file) = &target.file {
                        let url = client.http().url(&attachments::attachment_url(file.id));
                        clipboard::copy_place_link(&ctx, &url, app.toasts);
                    }
                }
                MenuChoice::Entry(MenuEntry::OpenOriginal) => {
                    if let Some(file) = &target.file {
                        let url = client.http().url(&attachments::attachment_url(file.id));
                        open_message_link(&ctx, app, &url);
                    }
                }
                MenuChoice::Entry(MenuEntry::SaveFile) => {
                    if let Some(file) = &target.file {
                        let url = attachments::download_url(file.id);
                        attachments::download(&ctx, client, &url, &file.filename);
                    }
                }
                MenuChoice::Entry(MenuEntry::CopyLink) => {
                    if let Some(link) = &target.link {
                        clipboard::copy_message(&ctx, link, app.toasts);
                    }
                }
                MenuChoice::Entry(MenuEntry::OpenLink) => {
                    if let Some(link) = &target.link {
                        open_message_link(&ctx, app, link);
                    }
                }
                MenuChoice::Entry(MenuEntry::CopyMessageLink) => {
                    let link = client.http().url(&message_path(conv.server, channel, id));
                    clipboard::copy_place_link(&ctx, &link, app.toasts);
                }
                MenuChoice::Entry(MenuEntry::Reply) => {
                    let composer = chat.composers.entry(channel).or_default();
                    let notify = !ctx.input(|i| i.modifiers.shift);
                    composer.reply = Some(super::composer::Replying::to(&message, notify));
                    composer.focus = true;
                }
                MenuChoice::Entry(MenuEntry::Forward) => {
                    let path = message_path(conv.server, channel, id);
                    let dialog =
                        super::forward::ForwardDialog::new(&message, path, names, channels);
                    chat.forward = Some(dialog);
                }
                MenuChoice::Entry(MenuEntry::Edit) => {
                    pane.edit_message(id, &message.content, &conv.members);
                }
                MenuChoice::Entry(MenuEntry::ViewReactions) => {
                    pane.reactors = shown.into_iter().next().map(|first| (id, first.emoji));
                }
                MenuChoice::Entry(MenuEntry::CopyText) => {
                    let text = written(&message, conv);
                    clipboard::copy_message(&ctx, &text, app.toasts);
                }
                MenuChoice::Entry(MenuEntry::Pin) => pane.confirm_pin = Some(id),
                MenuChoice::Entry(MenuEntry::Unpin) => client.set_pin(channel, id, false),
                MenuChoice::Entry(MenuEntry::Save) => {
                    client.change_bookmark(id, BookmarkChange::Save);
                }
                MenuChoice::Entry(MenuEntry::Unsave) => {
                    client.change_bookmark(id, BookmarkChange::Remove);
                }
                MenuChoice::Entry(MenuEntry::Remind | MenuEntry::ChangeReminder) => {
                    crate::screens::shell::overlays::open_reminder(&ctx, client, id);
                }
                MenuChoice::Entry(MenuEntry::MarkUnread) => {
                    pane.hold = Some(super::hold::UnreadHold::begin(pane.at_latest));
                    client.mark_unread(channel, id);
                }
                MenuChoice::Entry(MenuEntry::Report) => {
                    chat.requests.push(super::ChatRequest::Report {
                        message: id,
                        author: message.author.id,
                        name: message.author.shown_name().to_owned(),
                    });
                }
                MenuChoice::Entry(MenuEntry::Flag) => {
                    let text = if message.content.is_empty() {
                        let names = message.attachments.iter().map(|f| f.shown_name());
                        names.collect::<Vec<_>>().join(", ")
                    } else {
                        written(&message, conv)
                    };
                    chat.requests.push(super::ChatRequest::Flag {
                        message: id,
                        name: message.author.shown_name().to_owned(),
                        excerpt: gelabber_client::store::excerpt(&text),
                    });
                }
                MenuChoice::Entry(MenuEntry::BanAccount) => {
                    if let Some(server) = ban_server {
                        crate::screens::shell::overlays::ask(
                            &ctx,
                            crate::screens::shell::overlays::Question::ban(
                                server,
                                message.author.id,
                                message.author.shown_name(),
                            ),
                        );
                    }
                }
                MenuChoice::Entry(MenuEntry::Delete) => {
                    if ctx.input(|i| i.modifiers.shift) {
                        client.delete_message(id);
                    } else {
                        pane.confirm_delete = Some(id);
                    }
                }
            }
        }
    }
    super::poll_dialogs::show(&ctx, client, app.images, chat, channel);
    super::forward::show(&ctx, app, &mut chat.forward);
    let pane = chat.panes.entry(channel).or_default();

    super::delete_question::show(&ctx, client, pane, me, names, channels);
    super::pins::question(&ctx, client, pane, channel, names, channels);

    let own = OwnEmoji {
        list: &conv.emoji,
        images: app.images,
    };
    super::reaction_dialog::show(&ctx, client, conv, pane, &mut chat.requests, me, own, now_t);
    // The reaction picker.
    if let Some(id) = pane.picker {
        let given = client.with_state(|s| {
            let message = s.find_message(id)?;
            let votes = super::reactions::votes(&pane.intents, id);
            let shown = super::reactions::displayed(&message.reactions, me, &votes, &conv.emoji);
            Some(super::reactions::given_by(&shown, me))
        });
        let given = given.unwrap_or_default();
        match emoji::show(
            &ctx,
            ("reaction", id),
            texts::reactions_pick(),
            me,
            own,
            &given,
            &mut chat.picker,
        ) {
            Some(emoji::PickerEvent::Picked { emoji, keep_open }) => {
                let pane = chat.panes.entry(channel).or_default();
                let add = !given.iter().any(|g| same_reaction(g, &emoji));
                react(&ctx, client, pane, me, id, &emoji, add, now_t);
                // With Shift the picker stays for the next reaction.
                if !keep_open {
                    pane.picker = None;
                    chat.picker = Default::default();
                }
            }
            Some(emoji::PickerEvent::Closed) => {
                chat.panes.entry(channel).or_default().picker = None;
                chat.picker = Default::default();
            }
            None => {}
        }
    }
    // The composer's emoji picker.
    let open = chat.composers.get(&channel).is_some_and(|c| c.emoji_open);
    if open {
        match emoji::show(
            &ctx,
            ("composer", channel),
            texts::composer_insert_emoji(),
            me,
            own,
            &[],
            &mut chat.picker,
        ) {
            Some(emoji::PickerEvent::Picked { emoji, keep_open }) => {
                emoji_usage::record(&ctx, me, &emoji, emoji_usage::Use::Insert);
                let composer = chat.composers.entry(channel).or_default();
                // With Shift the picker stays open and keeps the keyboard;
                // the next emoji goes after this one.
                composer.insert(&emoji, !keep_open);
                if !keep_open {
                    composer.emoji_open = false;
                    chat.picker = Default::default();
                }
            }
            Some(emoji::PickerEvent::Closed) => {
                let composer = chat.composers.entry(channel).or_default();
                composer.emoji_open = false;
                // After picks with Shift the keyboard returns to the draft,
                // as the web's dialog returns it to the page.
                composer.focus = true;
                chat.picker = Default::default();
            }
            None => {}
        }
    }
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
    // The composer's GIF picker.
    let open = chat.composers.get(&channel).is_some_and(|c| c.gif_open);
    if open {
        match gif::show(&ctx, client, app.images, &mut chat.gif) {
            Some(Some(picked)) => {
                // A server before v0.23 takes a GIF only on its own; remove
                // in v0.24.
                let takes_text =
                    client.with_state(|s| s.gifs.as_ref().is_some_and(|g| g.favourites));
                let composer = chat.composers.entry(channel).or_default();
                composer.gif_open = false;
                composer.focus = true;
                if takes_text && composer.holds_gifs() {
                    composer.gif = Some(picked);
                    composer.set_file_error(None);
                } else {
                    let reply = composer.reply.take().map(super::composer::Replying::sent);
                    client.send_gif(channel, "", picked, reply);
                    chat.panes.entry(channel).or_default().to_latest = true;
                }
                chat.gif = Default::default();
            }
            Some(None) => {
                let composer = chat.composers.entry(channel).or_default();
                composer.gif_open = false;
                composer.focus = true;
                chat.gif = Default::default();
            }
            None => {}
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

/// The reactions that lead a message's menu, before "more".
const QUICK: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🎉"];

enum MenuChoice {
    React(String, bool),
    Picker,
    Entry(MenuEntry),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuEntry {
    CopySelection,
    CopyImage,
    /// The address of the file (GEL-132).
    CopyFileLink,
    OpenOriginal,
    SaveFile,
    CopyLink,
    OpenLink,
    Reply,
    /// Into other conversations (GEL-151).
    Forward,
    Edit,
    /// Who reacted (GEL-100).
    ViewReactions,
    CopyText,
    /// The message's own address (GEL-310).
    CopyMessageLink,
    /// For the whole conversation (GEL-116).
    Pin,
    Unpin,
    /// For this account alone, later (GEL-120).
    Save,
    Unsave,
    Remind,
    ChangeReminder,
    /// The conversation unread from this message on (GEL-225).
    MarkUnread,
    /// Someone else's message to the operator (GEL-131).
    Report,
    /// Someone else's message to the server's moderators (GEL-136).
    Flag,
    /// The account of a former member, for a moderator (GEL-121).
    BanAccount,
    Delete,
}

impl MenuEntry {
    /// Whether it is about what was clicked, not the whole message.
    fn of_target(self) -> bool {
        matches!(
            self,
            Self::CopySelection
                | Self::CopyImage
                | Self::CopyFileLink
                | Self::OpenOriginal
                | Self::SaveFile
                | Self::CopyLink
                | Self::OpenLink
        )
    }

    /// `file`: the one the menu is also about.
    fn look(self, file: Option<&Attachment>) -> (crate::icons::Icon, &'static str) {
        use crate::icons::Icon;
        match self {
            Self::CopySelection => (Icon::Copy, common::copy()),
            Self::CopyImage => (Icon::Copy, texts::image_copy()),
            Self::CopyFileLink => (Icon::Link, texts::place_link_copy()),
            Self::OpenOriginal => (Icon::External, texts::menu_open_original()),
            Self::SaveFile if file.is_some_and(is_picture) => (Icon::Download, texts::image_save()),
            Self::SaveFile => (Icon::Download, common::save()),
            Self::CopyLink => (Icon::Copy, texts::menu_copy_link()),
            Self::OpenLink => (Icon::Link, texts::menu_open_link()),
            Self::Reply => (Icon::Reply, texts::row_reply()),
            Self::Forward => (Icon::Forward, texts::forward_action()),
            Self::Edit => (Icon::Pencil, texts::row_edit()),
            Self::ViewReactions => (Icon::Smile, texts::menu_view_reactions()),
            Self::CopyText => (Icon::Copy, texts::menu_copy_text()),
            Self::CopyMessageLink if file.is_some() => {
                (Icon::Link, texts::menu_copy_message_link())
            }
            Self::CopyMessageLink => (Icon::Link, texts::place_link_copy()),
            Self::Pin => (Icon::Pin, texts::menu_pin()),
            Self::Unpin => (Icon::Pin, texts::menu_unpin()),
            Self::Save => (Icon::Bookmark, texts::bookmarks_save()),
            Self::Unsave => (Icon::Bookmark, texts::bookmarks_unsave()),
            Self::Remind => (Icon::Clock, texts::bookmarks_remind_me()),
            Self::ChangeReminder => (Icon::Clock, texts::bookmarks_change_reminder()),
            Self::MarkUnread => (Icon::EyeOff, texts::menu_mark_unread()),
            Self::Report => (Icon::Warning, texts::menu_report()),
            Self::Flag => (Icon::Warning, texts::menu_flag()),
            Self::BanAccount => (Icon::Lock, texts::menu_ban_account()),
            Self::Delete => (Icon::Trash, common::delete()),
        }
    }
}

fn is_picture(file: &Attachment) -> bool {
    attachments::is_image(&file.content_type)
}

/// What the account has of a message it can save for later (GEL-120).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Saved {
    No,
    Bookmark,
    Reminder,
}

/// Which rows the message's menu may show, besides those `target` decides.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct MenuRights {
    pub reply: bool,
    pub forward: bool,
    pub edit: bool,
    /// Someone reacted.
    pub reactions: bool,
    /// The message has text to copy.
    pub text: bool,
    pub report: bool,
    pub flag: bool,
    pub ban: bool,
    pub delete: bool,
    /// Whether the message is pinned; `None` where it cannot be changed.
    pub pinned: Option<bool>,
    /// `None` where it cannot be saved.
    pub saved: Option<Saved>,
    /// Anything but a preview of the server as a role (GEL-110).
    pub mark_unread: bool,
}

/// The menu's rows below the quick reactions, in order.
pub(super) fn menu_entries(target: &row::MenuTarget, rights: MenuRights) -> Vec<MenuEntry> {
    let file = target.file.is_some();
    let picture = target.file.as_deref().is_some_and(is_picture);
    [
        (target.selection.is_some(), MenuEntry::CopySelection),
        (picture, MenuEntry::CopyImage),
        (file, MenuEntry::CopyFileLink),
        (picture, MenuEntry::OpenOriginal),
        (file, MenuEntry::SaveFile),
        (target.link.is_some(), MenuEntry::CopyLink),
        (target.link.is_some(), MenuEntry::OpenLink),
        (rights.reply, MenuEntry::Reply),
        (rights.forward, MenuEntry::Forward),
        (rights.edit, MenuEntry::Edit),
        (rights.reactions, MenuEntry::ViewReactions),
        (rights.text, MenuEntry::CopyText),
        (true, MenuEntry::CopyMessageLink),
        (rights.pinned == Some(false), MenuEntry::Pin),
        (rights.pinned == Some(true), MenuEntry::Unpin),
        (rights.saved == Some(Saved::No), MenuEntry::Save),
        (
            rights.saved.is_some_and(|s| s != Saved::No),
            MenuEntry::Unsave,
        ),
        (
            rights.saved.is_some_and(|s| s != Saved::Reminder),
            MenuEntry::Remind,
        ),
        (
            rights.saved == Some(Saved::Reminder),
            MenuEntry::ChangeReminder,
        ),
        (rights.mark_unread, MenuEntry::MarkUnread),
        (rights.flag, MenuEntry::Flag),
        (rights.report, MenuEntry::Report),
        (rights.ban, MenuEntry::BanAccount),
        (rights.delete, MenuEntry::Delete),
    ]
    .into_iter()
    .filter_map(|(shown, entry)| shown.then_some(entry))
    .collect()
}

/// One person in a moderator's menu of reactions: the name, then
/// "Entfernen" at the end of the row.
fn reactor_row(ui: &mut Ui, name: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width().max(220.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), egui::Sense::hover());
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(8.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let block = Block::single(&row, name, crate::text::UI, theme.c.text);
    let (at, response) = row.allocate_exact_size(block.size(), egui::Sense::hover());
    block.paint(row.painter(), at.min);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add(Button::new(texts::reactions_remove_user()).small().ghost())
            .clicked()
    })
    .inner
}

/// An entry of the message menu for the keyboard and screen readers: its
/// name, the focus as the menu opens and its ring.
fn menu_focus(ui: &Ui, response: &egui::Response, label: &str, radius: f32) {
    crate::widgets::announce(response, egui::Role::MenuItem, label);
    crate::widgets::popover::focus_first(response);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring_edge(ui.painter(), response.rect, radius, &theme);
    }
}

/// `.lr-message-menu-item`: gap 10, min-height 32, padding 0 10, icon 18.
fn menu_row(
    ui: &mut Ui,
    id: egui::Id,
    icon: crate::icons::Icon,
    label: &str,
    danger: bool,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width().max(220.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), egui::Sense::hover());
    let response = ui.interact(rect, id, egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, crate::theme::corner(5.0), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    menu_focus(ui, &response, label, 5.0);
    let fg = if danger { c.danger } else { c.text };
    crate::icons::paint(
        ui.painter(),
        icon,
        pos2(rect.left() + 10.0, rect.center().y - 9.0),
        18.0,
        if danger { c.danger } else { c.muted },
    );
    let block = Block::single(ui, label, crate::text::UI, fg);
    block.paint(
        ui.painter(),
        pos2(
            rect.left() + 10.0 + 18.0 + 10.0,
            rect.center().y - block.height() / 2.0,
        ),
    );
    if danger {
        crate::widgets::Tooltip::new(texts::menu_delete_hint())
            .on_hover(&response, crate::widgets::tooltip::Side::Above);
    }
    response.clicked()
}
