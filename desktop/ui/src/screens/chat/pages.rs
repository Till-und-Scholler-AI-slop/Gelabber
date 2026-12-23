use super::dm_note::DmNote;
use super::mentions::{self, Member};
use super::pane::Start;
use super::start_note::StartNote;
use super::{
    Closed, Conversation, DmPeer, GroupHead, chat_state, denied, ensure_workspace, notice,
    show_conversation,
};
use crate::app::AppCtx;
use crate::theme::Theme;
use egui::{Ui, pos2};
use gelabber_client::store::conversation_call;
use gelabber_client::{ChannelKind, Permission, Talk};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

/// A server text channel: header and body, drawn into `ui.max_rect()`.
pub fn channel_page(ui: &mut Ui, app: &mut AppCtx, server: Uuid, channel: Uuid) {
    server_conversation(ui, app, server, channel, None);
}

/// The chat of a voice channel (GEL-211, components/VoiceChat.tsx) or, in
/// its call (GEL-322), of a conversation, drawn into `ui.max_rect()`:
/// beside the stage (`column`) or in its place.
/// Whether its close button was pressed.
pub fn voice_chat(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    channel: Uuid,
    column: bool,
) -> bool {
    if conversation_call(server, channel) {
        conversation(ui, app, channel, Some(column))
    } else {
        server_conversation(ui, app, server, channel, Some(column))
    }
}

fn server_conversation(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    channel: Uuid,
    voice_chat: Option<bool>,
) -> bool {
    let chat = chat_state(ui.ctx());
    ensure_workspace(app.client, &mut chat.lock());
    app.client.open_server_channel(server, channel);
    let now = app.client.http().server_now();
    let kind = if voice_chat.is_some() {
        ChannelKind::Voice
    } else {
        ChannelKind::Text
    };
    // None: the server is not loaded yet; Some(None): no such channel of
    // that kind.
    let ctx = ui.ctx().clone();
    let conversation = app.client.with_state(|s| {
        let detail = s.detail(server)?;
        let me = s.me().map(|u| u.id).unwrap_or_default();
        let ch = detail
            .channels
            .iter()
            .find(|c| c.id == channel && c.kind == kind);
        let can = |p| detail.server.can(p);
        // A preview of the server sends and changes nothing (GEL-110).
        let preview = s.previewing(server);
        // No message yet, and none older to load (GEL-103).
        let empty = s
            .messages(channel)
            .is_none_or(|h| h.messages.is_empty() && h.pending.is_empty() && !h.has_more);
        Some(ch.map(|ch| {
            // A text channel's "Schreiben" list (GEL-92); a voice channel's
            // list is about speaking, its chat follows `send_messages`.
            let only_roles = match detail.talks_in(ch.id, me) {
                Talk::Only(roles) if voice_chat.is_none() && can(Permission::SendMessages) => {
                    Some(roles)
                }
                _ => None,
            };
            let writes = can(Permission::SendMessages) && only_roles.is_none();
            // One's own timeout (GEL-113), rules to accept first (GEL-160)
            // or waiting period (GEL-157) hold back writing and reacting.
            let hold = crate::timeout::hold(&ctx, &detail.server, now);
            let held = hold
                .filter(|_| writes && !preview)
                .map(|hold| crate::timeout::sentence(hold, now));
            Conversation {
                channel,
                server: Some(server),
                title: ch.name().to_owned(),
                mention: '#',
                start: Start::Channel {
                    name: ch.name().to_owned(),
                    voice: voice_chat.is_some(),
                    note: StartNote::of(detail, ch, empty),
                },
                can_send: writes && !preview && held.is_none(),
                only_roles,
                held,
                preview,
                preview_writes: preview && writes,
                can_react: detail.server.may_react() && !preview && hold.is_none(),
                can_send_files: can(Permission::SendFiles) && !preview,
                can_moderate: can(Permission::ManageMessages),
                can_pin: detail.server.may_pin() && !preview,
                can_ban: can(Permission::ModerateMembers) && !preview,
                can_everyone: can(Permission::MentionEveryone),
                // Names in drafts resolve against every member, role,
                // channel and emoji.
                members: mentions::server_members(detail),
                emoji: detail.emoji.clone(),
                peer: None,
                group: None,
                muted: s.read.get(&channel).is_some_and(|r| r.is_muted(now)),
                mentionable: Member::with_nicknames(mentions::mentionable(detail, ch), s),
                limited: ch.limited,
                topic: ch.topic.clone().flatten(),
                request: None,
                closed: None,
                voice_chat,
            }
        }))
    });
    match conversation {
        // Not loaded yet: the page background, like MainSkeleton's, or the
        // load error inside `p-6`.
        None => {
            let theme = Theme::of(ui.ctx());
            let page = ui.max_rect();
            ui.painter().rect_filled(page, 0.0, theme.c.bg);
            if let Some(pending) = app.client.with_state(|s| notice::channel_error(s, server)) {
                let at = pos2(page.left() + 24.0, page.top() + 24.0);
                let message = texts::load_channel();
                if notice::load_error(ui, at, page.width() - 48.0, message, pending) {
                    app.client.refresh_server(server);
                }
            }
        }
        // The channel is gone (or is a voice channel, which the voice page
        // draws): the server's first text channel, else its overview. A
        // deleted one says so in a toast (`Client::on_gateway`).
        Some(None) => {
            let gone = app.client.with_state(|s| {
                let detail = s
                    .detail(server)
                    .filter(|d| !d.channels.iter().any(|c| c.id == channel))?;
                Some(crate::screens::shell::channel_sidebar::first_text_channel(
                    detail,
                ))
            });
            match gone {
                // A message link to a channel this account does not see (one
                // limited to roles) says so, without its name (GEL-310).
                Some(_) if denied(&mut chat.lock(), channel, ui.ctx().cumulative_frame_nr()) => {
                    notice::no_access(ui);
                }
                Some(Some(first)) => app.nav.replace(&format!("/s/{server}/c/{first}")),
                Some(None) => app.nav.replace(&format!("/s/{server}")),
                None => {}
            }
        }
        Some(Some(c)) => return show_conversation(ui, app, c),
    }
    false
}

/// A group of friends (GEL-311): as a DM, with every member to mention and
/// no one person in the header.
fn group_conversation(
    s: &gelabber_client::State,
    group: &gelabber_client::Group,
    now: gelabber_client::Timestamp,
) -> Conversation {
    let me = s.me().map(|u| u.id).unwrap_or_default();
    let title = s.group_label(group);
    let members: Vec<Member> = group
        .members
        .iter()
        .map(|m| {
            Member::person(m.id, m.shown_name()).with_face(mentions::Face {
                avatar: m.avatar_url.clone(),
                username: None,
                nickname: None,
                account: None,
                bot: false,
            })
        })
        .collect();
    let faces = group
        .others(me)
        .take(2)
        .map(|m| (m.id, m.shown_name().to_owned(), m.avatar_url.clone()))
        .collect();
    Conversation {
        channel: group.id,
        server: None,
        title: title.clone(),
        mention: '@',
        start: Start::Group { name: title },
        can_send: true,
        only_roles: None,
        held: None,
        preview: false,
        preview_writes: false,
        can_react: true,
        can_send_files: true,
        can_moderate: false,
        can_pin: true,
        can_ban: false,
        can_everyone: false,
        mentionable: Member::with_nicknames(members.clone(), s),
        members,
        emoji: Vec::new(),
        group: Some(GroupHead {
            faces,
            count: group.members.len(),
        }),
        peer: None,
        muted: s.read.get(&group.id).is_some_and(|r| r.is_muted(now)),
        limited: false,
        topic: None,
        request: None,
        closed: None,
        voice_chat: None,
    }
}

/// A DM conversation: header and body, drawn into `ui.max_rect()`.
pub fn dm_page(ui: &mut Ui, app: &mut AppCtx, channel: Uuid) {
    conversation(ui, app, channel, None);
}

/// [`dm_page`], or with `voice_chat` the chat of its call ([`voice_chat`]).
fn conversation(ui: &mut Ui, app: &mut AppCtx, channel: Uuid, voice_chat: Option<bool>) -> bool {
    let chat = chat_state(ui.ctx());
    ensure_workspace(app.client, &mut chat.lock());
    let now = app.client.http().server_now();
    let today = now.with_timezone(&chrono::Local).date_naive();
    let waving = chat.lock().panes.get(&channel).is_some_and(|p| p.waving);
    let found = app.client.with_state(|s| {
        // No message yet, and none older to load (GEL-289).
        let empty = s
            .messages(channel)
            .is_none_or(|h| h.messages.is_empty() && h.pending.is_empty() && !h.has_more);
        if let Some(group) = s.group(channel) {
            return Some((group_conversation(s, group, now), empty));
        }
        let dm = s.dm(channel)?;
        let me = s.me();
        let presence = crate::screens::shell::common::presence(s.presence_of(channel, dm.peer.id));
        let name = dm.peer.shown_name().to_owned();
        // Writing to a deleted account is refused (GEL-291).
        let open = !dm.blocked && !dm.peer.deleted;
        // One's own request took its last message (#563): the composer
        // waits for the answer and keeps its draft (GEL-318).
        let full = dm.request.is_some_and(|r| !r.incoming && r.remaining <= 0);
        let face = mentions::Face {
            avatar: dm.peer.avatar_url.clone(),
            username: None,
            nickname: None,
            account: None,
            bot: false,
        };
        let mut members = vec![Member::person(dm.peer.id, name.clone()).with_face(face)];
        if let Some(me) = me {
            members.push(
                Member::person(me.id, me.name.clone()).with_face(mentions::Face {
                    avatar: me.avatar_url.clone(),
                    username: Some(me.username.clone()),
                    nickname: None,
                    account: None,
                    bot: false,
                }),
            );
        }
        Some(Conversation {
            channel,
            server: None,
            // The header calls them by the viewer's nickname (GEL-313).
            title: s.display_name(dm.peer.id, &name).to_owned(),
            mention: '@',
            start: Start::Dm {
                id: dm.peer.id,
                name: name.clone(),
                avatar: dm.peer.avatar_url.clone(),
                note: DmNote::of(s, dm, empty, waving, today),
            },
            can_send: open && !full,
            only_roles: None,
            held: full.then(|| gelabber_i18n::friends::bar_outgoing_full(dm.peer.shown_name())),
            preview: false,
            preview_writes: false,
            can_react: open,
            can_send_files: dm.request.is_none(),
            can_moderate: false,
            can_pin: open && !dm.request.is_some_and(|r| r.incoming),
            can_ban: false,
            can_everyone: false,
            mentionable: Member::with_nicknames(members.clone(), s),
            members,
            emoji: Vec::new(),
            group: None,
            peer: Some(DmPeer {
                id: dm.peer.id,
                name,
                avatar: dm.peer.avatar_url.clone(),
                presence,
                deleted: dm.peer.deleted,
            }),
            muted: s.read.get(&channel).is_some_and(|r| r.is_muted(now)),
            limited: false,
            topic: None,
            request: dm.request.is_some().then(|| dm.clone()),
            closed: if dm.blocked {
                Some(Closed::Blocked(Box::new(dm.clone())))
            } else if dm.peer.deleted {
                Some(Closed::PeerDeleted)
            } else {
                None
            },
            voice_chat: None,
        })
        .map(|c| (c, empty))
    });
    // The "👋" is in the history: "👋 Winken" is gone.
    let found = found.map(|(c, empty)| {
        if !empty && let Some(pane) = chat.lock().panes.get_mut(&channel) {
            pane.waving = false;
        }
        c
    });
    // Each opening fetches the conversation itself (`useDm`), also one the
    // list already shows.
    let frame = ui.ctx().cumulative_frame_nr();
    let ask = {
        let mut chat = chat.lock();
        if chat
            .dm_shown
            .is_none_or(|(c, f)| c != channel || f + 1 < frame)
        {
            chat.dm_asked = None;
        }
        chat.dm_shown = Some((channel, frame));
        // Once the list is in (it would replace a DM fetched before it) or
        // failed, and again after the account data was reset, which drops
        // the answer to an earlier ask.
        let (ready, epoch) = app.client.with_state(|s| {
            let failed = matches!(s.op("bootstrap"), Some(gelabber_client::OpState::Failed(_)));
            (s.dms_loaded || failed, s.epoch())
        });
        let ask = ready && chat.dm_asked != Some((channel, epoch));
        if ask {
            chat.dm_asked = Some((channel, epoch));
        }
        ask
    };
    if ask {
        app.client.load_dm(channel);
    }
    let gone = app.client.with_state(|s| notice::dm_gone(s, channel));
    let error = app.client.with_state(|s| notice::dm_error(s, channel));
    match (found, error) {
        (Some(c), None) if !gone => {
            app.client.open_dm(channel);
            return show_conversation(ui, app, Conversation { voice_chat, ..c });
        }
        _ => {
            let theme = Theme::of(ui.ctx());
            let page = ui.max_rect();
            ui.painter().rect_filled(page, 0.0, theme.c.bg);
            // Gone: say why and go back to the list (#519), which already
            // dropped the DM. The answer is forgotten: opened again, the
            // page waits for a new one. Else the error, centred in `p-8`.
            if gone {
                app.toasts.notify(gelabber_i18n::dms::conversation_gone());
                app.client.clear_op(format!("dm_load:{channel}"));
                app.nav.replace("/d");
            } else if let Some(pending) = error {
                let message = texts::load_dm();
                let width =
                    (crate::text::Block::single(ui, message, crate::text::BODY, theme.c.text)
                        .width()
                        + 30.0)
                        .min(page.width() - 64.0);
                let at = pos2(page.center().x - width / 2.0, page.center().y - 40.0);
                if notice::load_error(ui, at, width, message, pending) {
                    app.client.load_dm(channel);
                }
            }
        }
    }
    false
}
