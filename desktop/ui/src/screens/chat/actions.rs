use super::composer::ComposerState;
use super::content::ContentAction;
use super::emoji_codes::draft_to_wire;
use super::overlays::written;
use super::pane::{PaneState, Saving};
use super::poll::PollAction;
use super::row::RowAction;
use super::{
    ChatState, Conversation, alt_text, attachments, clipboard, composer, context, emoji_usage,
    mentions, place, player, poll_dialogs, row, text_file,
};
use crate::app::AppCtx;
use crate::screens::settings::themes;
use crate::task::{Pending, poll};
use egui::Ui;
use gelabber_client::{Client, FileEdit, same_reaction};
use std::collections::HashMap;
use uuid::Uuid;

/// Why the edit `draft` cannot be saved (`validateContent`). An emptied
/// text is no error: the message keeps files or a GIF, or the save asks to
/// delete it ([`leaves_nothing`]).
fn edit_error(
    ctx: &egui::Context,
    conv: &Conversation,
    draft: &str,
    picked: &HashMap<String, Uuid>,
) -> Option<String> {
    let wire = draft_to_wire(ctx, draft, &conv.members, picked);
    composer::validate_content(&wire)
        .filter(|code| *code != "required")
        .map(|code| crate::rules::field_message("content", code))
}

/// Whether an edit of `id` to `draft` without the `removed` files leaves neither text
/// nor a file nor a GIF of the message.
fn leaves_nothing(client: &Client, id: Uuid, draft: &str, removed: &[Uuid]) -> bool {
    draft.trim().is_empty()
        && client.with_state(|s| {
            s.find_message(id).is_some_and(|m| {
                m.gif.is_none() && m.attachments.iter().all(|f| removed.contains(&f.id))
            })
        })
}

/// The editor's error for this frame, and an edit on its way: saved, it is
/// forgotten; turned down, the editor opens again with what was typed.
pub(super) fn settle_edit(
    ctx: &egui::Context,
    pane: &mut PaneState,
    client: &Client,
    conv: &Conversation,
) {
    if let Some(saving) = pane.saving.take() {
        let (failed, saved) = client.with_state(|s| {
            (
                s.failures(&format!("edit:{}", saving.id)) != saving.failures,
                s.find_message(saving.id).is_none_or(|m| {
                    let files = &saving.files;
                    m.content == saving.wire
                        && m.attachments.iter().all(|f| {
                            let marked = files.spoilers.get(&f.id);
                            !files.removed.contains(&f.id)
                                && marked.is_none_or(|spoiler| *spoiler == f.spoiler)
                        })
                }),
            )
        });
        if failed {
            if pane.editing.is_none() {
                pane.start_edit(saving.id, saving.draft);
                pane.edit_ui.picked = saving.picked;
                pane.edit_ui.files = saving.files;
            }
        } else if !saved {
            pane.saving = Some(saving);
        }
    }
    pane.edit_error = pane
        .editing
        .as_ref()
        .and_then(|(_, draft)| edit_error(ctx, conv, draft, &pane.edit_ui.picked));
}

/// The answered message was deleted, here or while a stored draft waited
/// for the next start: the draft is a normal message then
/// (`refreshReplyTarget`, `useReplyCheck`).
pub(super) fn settle_reply(
    ctx: &egui::Context,
    composer: &mut ComposerState,
    client: &Client,
    channel: Uuid,
) {
    let Some(reply) = &mut composer.reply else {
        composer.reply_check = None;
        return;
    };
    let id = reply.id;
    if client.with_state(|s| s.messages(channel).is_some_and(|h| h.was_deleted(id))) {
        composer.reply = None;
        return;
    }
    let Some(check) = composer.reply_check.as_mut().filter(|c| c.message == id) else {
        composer.reply_check = None;
        return;
    };
    let now = std::time::Instant::now();
    match poll(&mut check.request) {
        Some(Ok(context)) => {
            if let Some(original) = context.messages.iter().find(|m| m.id == id) {
                *reply = composer::Replying::to(original, reply.notify);
            }
            composer.reply_check = None;
        }
        Some(Err(error)) if matches!(error.status(), Some(403 | 404)) => composer.reply = None,
        Some(Err(_)) => {
            check.again_at = Some(now + super::ASK_RETRY);
            ctx.request_repaint_after(super::ASK_RETRY);
        }
        None if check.request.is_some() => {}
        None => match check.again_at.filter(|at| *at > now) {
            Some(at) => ctx.request_repaint_after(at - now),
            None => {
                let http = client.http().clone();
                check.request = Some(Pending::spawn(client, async move {
                    http.message_context(channel, id).await
                }));
            }
        },
    }
}

/// A link in a message: a page of this instance opens in the app
/// (GEL-310), any other address in the system's browser, after a
/// question when it leads to another site (GEL-161).
pub(crate) fn open_message_link(ctx: &egui::Context, app: &mut AppCtx, href: &str) {
    let base = app.client.http().base();
    match crate::links::in_app(base, href) {
        Some(path) => app.nav.navigate(&path),
        None => crate::screens::shell::overlays::open_link(ctx, base, href),
    }
}

/// The address of a message: its conversation's with `?m=`; a direct
/// message has no server.
pub(super) fn message_path(server: Option<Uuid>, channel: Uuid, message: Uuid) -> String {
    let route = match server {
        Some(server) => crate::route::Route::Channel(server, channel),
        None => crate::route::Route::Dm(channel),
    };
    format!("{}?m={message}", route.path())
}

/// Where the reader is in the conversation: in the context shown, or in
/// the list.
pub(super) fn here(chat: &mut ChatState, channel: Uuid, now: f64) -> place::Place {
    let searching = chat
        .searches
        .get_mut(&channel)
        .is_some_and(|s| s.active(now));
    match chat.contexts.get(&channel) {
        Some(view) if view.query.is_some() == searching => view.place(),
        _ => chat
            .panes
            .get(&channel)
            .map_or(place::Place::Latest, PaneState::place),
    }
}

/// `jumpTo`: the search and the panel close; a loaded message is scrolled to, one that
/// is not opens in its context. `from`, where the reader was, is where
/// "Zurück zur vorherigen Stelle" goes back to.
pub(super) fn jump_to(
    chat: &mut ChatState,
    client: &Client,
    channel: Uuid,
    id: Uuid,
    from: Option<place::Place>,
) {
    if let Some(from) = from {
        chat.panes.entry(channel).or_default().back.push(from);
    }
    if let Some(s) = chat.searches.get_mut(&channel) {
        s.text.clear();
    }
    chat.panes.entry(channel).or_default().panel = None;
    let loaded = client.with_state(|s| s.messages(channel).is_some_and(|h| h.get(id).is_some()));
    if loaded {
        chat.contexts.remove(&channel);
        chat.panes.entry(channel).or_default().focus = Some(id);
    } else {
        chat.contexts
            .insert(channel, context::ContextState::new(id, None));
    }
}

/// "Zurück zur vorherigen Stelle": the place before the last jump, in the
/// list when it holds the row, otherwise in a context around it.
pub(super) fn go_back(chat: &mut ChatState, client: &Client, channel: Uuid) {
    let pane = chat.panes.entry(channel).or_default();
    let Some(place) = pane.back.pop() else {
        return;
    };
    let loaded =
        |id| client.with_state(|s| s.messages(channel).is_some_and(|h| h.get(id).is_some()));
    match place::restore(place, loaded) {
        place::Restore::Latest => {
            chat.contexts.remove(&channel);
            pane.to_latest = true;
        }
        place::Restore::List { id, offset } => {
            chat.contexts.remove(&channel);
            pane.place_at = Some((id, offset));
        }
        place::Restore::Context { target, id, offset } => {
            chat.contexts
                .insert(channel, context::ContextState::at(target, id, offset));
        }
    }
}

/// A message's author or someone it mentions (GEL-313): their profile, the
/// member profile in a server; with `menu` their person menu under `anchor`,
/// which gives the focus back to what opened it.
fn person(
    ui: &Ui,
    app: &mut AppCtx,
    conv: &Conversation,
    user: Uuid,
    name: String,
    anchor: egui::Rect,
    menu: bool,
) {
    use crate::screens::shell::person_menu::{self, Person, Surface};
    use crate::screens::shell::row_menu::{self, Owner};
    // A deleted account has no profile and no menu, also where a mention
    // still names it (a DM's peer).
    let deleted = app.client.with_state(|s| {
        s.conversation_peers()
            .iter()
            .any(|p| p.id == user && p.deleted)
    });
    if deleted {
        return;
    }
    if !menu {
        person_menu::open_profile(ui.ctx(), app, conv.server, user);
        return;
    }
    let surface = match conv.server {
        Some(_) => Surface::ServerChannel,
        None => Surface::Dm,
    };
    let writes = conv.server.is_some() && conv.can_send;
    let person = Person::new(user, name, surface)
        .in_server(conv.server)
        .write_in(writes.then_some(conv.channel));
    let opener = ui.memory(|m| m.focused());
    row_menu::open(ui.ctx(), Owner::Person(Box::new(person)), anchor, opener);
}

pub(super) fn row_action(
    ui: &mut Ui,
    app: &mut AppCtx,
    conv: &Conversation,
    pane: &mut PaneState,
    composer: &mut ComposerState,
    action: RowAction,
    now_t: f64,
) {
    let client = app.client;
    match action {
        RowAction::React(id, emoji, add) => {
            let me = client
                .with_state(|s| s.me().map(|u| u.id))
                .unwrap_or_default();
            react(ui.ctx(), client, pane, me, id, &emoji, add, now_t);
        }
        RowAction::Picker(id) => {
            pane.picker = Some((id, super::emoji::PickerState::short()));
        }
        RowAction::Reply(id, quiet) => {
            let reply = client.with_state(|s| {
                s.find_message(id)
                    .map(|m| super::composer::Replying::to(m, !quiet))
            });
            if let Some(reply) = reply {
                composer.reply = Some(reply);
                composer.focus = true;
            }
        }
        RowAction::StartEdit(id) => {
            let content = client.with_state(|s| s.find_message(id).map(|m| m.content.clone()));
            if let Some(content) = content {
                pane.edit_message(id, &content, &conv.members);
                // Back to the edit button afterwards (GEL-401).
                pane.keys.edit_opened(ui.ctx(), id);
            }
        }
        RowAction::Copy(id) => {
            let message = client.with_state(|s| s.find_message(id).cloned());
            if let Some(message) = message {
                clipboard::copy_message(ui.ctx(), &written(&message, conv), app.toasts);
            }
        }
        RowAction::Menu(id, anchor, target) => {
            // Opened from the keyboard, the menu takes the focus and gives
            // it back; after a click it stays where it is.
            let focused = ui.memory(|m| m.focused());
            pane.menu_opener = focused
                .filter(|f| pane.keys.within(id, *f) && crate::widgets::keyboard_focus(ui.ctx()));
            pane.menu = if pane.menu.is_some_and(|(m, _)| m == id) {
                None
            } else {
                Some((id, anchor))
            };
            pane.menu_target = target;
        }
        RowAction::Person {
            user,
            name,
            anchor,
            menu,
        } => person(ui, app, conv, user, name, anchor, menu),
        RowAction::ServerTag(server) => {
            crate::screens::shell::overlays::open_listing(ui.ctx(), server);
        }
        RowAction::Reactions(id, emoji) => {
            pane.menu = None;
            pane.reactors = Some((id, emoji));
        }
        // The bar's "Löschen" (Shift on my own message), as the menu's.
        RowAction::Delete(id, skip) => {
            super::delete_question::delete(client, pane, id, skip);
        }
        RowAction::Poll(id, action) => match action {
            PollAction::Vote(answer) => client.toggle_poll_vote(id, answer),
            PollAction::Voters(answer, text) => {
                pane.poll_voters = Some(poll_dialogs::Voters::new(id, answer, text));
            }
            PollAction::End => pane.confirm_end_poll = Some(id),
        },
        RowAction::ShowReply(id) => {
            pane.quotes_shown.insert(id);
        }
        RowAction::Original(path) => {
            let url = client.http().url(&path);
            open_message_link(ui.ctx(), app, &url);
        }
        // Taken before the rows' actions get here.
        RowAction::JumpTo(_) | RowAction::Invite(_) => {}
        RowAction::Content(id, content) => match content {
            ContentAction::OpenLink(href) => open_message_link(ui.ctx(), app, &href),
            ContentAction::RoleCard(role, anchor) => pane.role_card = Some((role, anchor)),
            ContentAction::OpenChannel(server, channel) => {
                let route = crate::route::Route::Channel(server, channel);
                app.nav.navigate(&route.path());
            }
            ContentAction::Person {
                user,
                name,
                anchor,
                menu,
            } => person(ui, app, conv, user, name, anchor, menu),
            ContentAction::RevealSpoiler(n) => {
                pane.revealed.entry(id).or_default().insert(n);
            }
            ContentAction::CopyCode(n, text) => {
                let copied = clipboard::copy(ui.ctx(), &text);
                pane.copied = Some((id, n, copied, now_t));
            }
        },
        RowAction::Media(media) => match media {
            attachments::MediaAction::Open(view) => pane.lightbox = Some(view),
            // The row's menu (`row::Painted::file_menu`).
            attachments::MediaAction::Menu(_) => {}
            attachments::MediaAction::EditAlt {
                message,
                attachment,
                name,
                text,
            } => {
                pane.alt = Some(alt_text::AltDialog::sent(
                    message,
                    attachment,
                    &name,
                    text.as_deref(),
                ));
            }
            attachments::MediaAction::External(url) => {
                let full = if url.starts_with('/') {
                    client.http().url(&url)
                } else {
                    url
                };
                crate::screens::shell::overlays::open_link(ui.ctx(), client.http().base(), &full);
            }
            attachments::MediaAction::Download { url, name } => {
                attachments::download(ui.ctx(), client, &url, &name);
            }
            attachments::MediaAction::OpenOutside { id, name } => {
                attachments::open_outside(ui.ctx(), client, id, &name);
            }
            attachments::MediaAction::Audio(id, action) => player::run(app.call, id, action),
            attachments::MediaAction::ExpandText(id, on) => text_file::expand(ui.ctx(), id, on),
            attachments::MediaAction::OpenText(att) => {
                pane.text_view = Some(text_file::TextView::new(*att));
            }
            attachments::MediaAction::TryTheme(theme) => themes::try_on_file(ui.ctx(), *theme),
            attachments::MediaAction::KeepTheme(theme) => {
                themes::keep_file(ui.ctx(), app, *theme);
            }
            attachments::MediaAction::RemovePreviews(id) => client.suppress_previews(id),
        },
        RowAction::Star(gif, keep) => client.star_gif(&gif, keep),
        RowAction::Retry(nonce) => client.retry_send(conv.channel, nonce),
        RowAction::Discard(nonce) => client.discard_pending(conv.channel, nonce),
        RowAction::Cancel(nonce) => match client.stop_upload(conv.channel, nonce) {
            Some(row) => take_back(client, conv, composer, row),
            None => client.cancel_queued(conv.channel, nonce),
        },
        RowAction::TakeBack(nonce) => {
            let row = client.with_state(|s| {
                let history = s.messages(conv.channel)?;
                history.pending.iter().find(|p| p.nonce == nonce).cloned()
            });
            if let Some(row) = row {
                take_back(client, conv, composer, row);
            }
        }
        RowAction::SaveEdit(id) => {
            let Some((_, draft)) = &pane.editing else {
                return;
            };
            if leaves_nothing(client, id, draft, &pane.edit_ui.files.removed) {
                super::delete_question::delete(client, pane, id, false);
                pane.keys.edit_closed(id);
            } else if edit_error(ui.ctx(), conv, draft, &pane.edit_ui.picked).is_none()
                && let Some((_, draft)) = pane.editing.take()
            {
                pane.keys.edit_closed(id);
                let wire = draft_to_wire(ui.ctx(), &draft, &conv.members, &pane.edit_ui.picked);
                let picked = std::mem::take(&mut pane.edit_ui.picked);
                let files = std::mem::take(&mut pane.edit_ui.files);
                save_edit(client, pane, id, draft, picked, files, wire);
            }
        }
        RowAction::EditEmoji(id) => {
            pane.edit_ui.emoji_open = pane.editing.as_ref().is_some_and(|(e, _)| *e == id);
        }
        RowAction::CancelEdit => {
            if let Some((id, _)) = pane.editing.take() {
                pane.keys.edit_closed(id);
            }
        }
    }
}

/// Sends the edit `wire` of `id`, kept as `draft` until the server has it:
/// turned down, the editor opens with it.
pub(super) fn save_edit(
    client: &Client,
    pane: &mut PaneState,
    id: Uuid,
    draft: String,
    picked: HashMap<String, Uuid>,
    files: FileEdit,
    wire: String,
) {
    let failures = client.with_state(|s| s.failures(&format!("edit:{id}")));
    client.edit_message(id, &wire, &files);
    pane.saving = Some(Saving {
        id,
        draft,
        picked,
        files,
        wire,
        failures,
    });
}

/// Puts an unsent message back into the composer; without room for it
/// there, it stays in the list. So does a voice message, which the composer
/// cannot hold.
fn take_back(
    client: &Client,
    conv: &Conversation,
    composer: &mut ComposerState,
    row: gelabber_client::PendingMessage,
) {
    if row.files.iter().any(|f| f.voice.is_some()) {
        return;
    }
    let text = mentions::from_wire(&row.content, &conv.members);
    let names = mentions::names_in(&row.content, &conv.members);
    let (nonce, limits) = (row.nonce, client.with_state(super::attachment_limits));
    if composer.take_back(text, row, limits) {
        composer.picked.extend(names);
        client.discard_pending(conv.channel, nonce);
    }
}

/// A recording as the file of its message.
pub(super) fn voice_file(
    recording: gelabber_call::VoiceRecording,
) -> gelabber_client::OutgoingFile {
    let gelabber_call::VoiceRecording {
        data,
        duration_ms,
        waveform,
    } = recording;
    gelabber_client::OutgoingFile {
        filename: format!("{}.ogg", gelabber_i18n::chat::voice_message_file_name()),
        content_type: "audio/ogg".into(),
        data: data.into(),
        description: None,
        voice: Some(gelabber_client::Voice::new(duration_ms, &waveform)),
        spoiler: false,
    }
}

/// A reaction this account gives counts as a use for the picker's "Häufig
/// verwendet" (useReaction.ts); one taken back does not.
pub(super) fn note_reaction(ctx: &egui::Context, me: Uuid, emoji: &str, add: bool) {
    if add {
        emoji_usage::record(ctx, me, emoji, emoji_usage::Use::Reaction);
    }
}

/// The bar's three quick reactions for this pane: the most used reactions
/// when the conversation opened, filled up from 👍 ❤️ 😂 (GEL-177).
pub(super) fn pane_quick(ctx: &egui::Context, me: Uuid, pane: &mut PaneState) -> Vec<String> {
    pane.quick
        .get_or_insert_with(|| {
            row::quick_reactions(emoji_usage::ranked(
                ctx,
                me,
                Some(emoji_usage::Use::Reaction),
                3,
            ))
        })
        .clone()
}

/// The one way the chat sets a reaction (chip, menu, picker): the
/// optimistic intent, the request, the count.
#[allow(clippy::too_many_arguments)]
pub(super) fn react(
    ctx: &egui::Context,
    client: &Client,
    pane: &mut PaneState,
    me: Uuid,
    id: Uuid,
    emoji: &str,
    add: bool,
    now_t: f64,
) {
    // A server's emoji stays the reaction it is under an older name.
    let given = client.with_state(|s| {
        let given = &s.find_message(id)?.reactions;
        let same = given.iter().find(|r| same_reaction(&r.emoji, emoji))?;
        Some(same.emoji.clone())
    });
    let emoji = given.as_deref().unwrap_or(emoji);
    let first = add && given.is_none();
    super::reactions::changed(ctx, row::row_id(id), emoji, first);
    pane.intents.insert((id, emoji.to_owned()), (add, now_t));
    client.set_reaction(id, emoji, add);
    note_reaction(ctx, me, emoji, add);
}
