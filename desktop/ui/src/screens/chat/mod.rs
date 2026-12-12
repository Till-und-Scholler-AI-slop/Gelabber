//! Text channels and DMs: the page header and the message pane with its
//! composer (web components/MessagePane.tsx, pages/ChannelPage.tsx,
//! pages/DmChannelPage.tsx).

pub(crate) mod alt_text;
pub(crate) mod attachments;
pub mod clipboard;
mod composer;
pub(crate) mod content;
mod context;
mod emoji;
mod emoji_usage;
mod files;
mod gif;
mod header;
mod invite_card;
pub(crate) use header::members_toggle;
mod list_keys;
pub mod markdown;
pub(crate) mod mentions;
mod notice;
mod pane;
pub(crate) mod pictures;
mod place;
mod reactions;
mod row;
mod search;
pub mod time;

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Rect, Ui, pos2, vec2};
use gelabber_client::{ChannelKind, Client, Permission};
use gelabber_i18n::{chat as texts, common};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::text::{Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::{Button, Modal, Presence};
/// The composer's text field in a channel (the floating view's tests).
#[cfg(test)]
pub(crate) use composer::edit_id as composer_field;
use composer::{ComposerAction, ComposerInput, ComposerState};
use content::ContentAction;
use mentions::Member;
use pane::{ListAction, ListInput, PaneState, Start};
use row::RowAction;

/// `TYPING_BAR_PX` (ws/live.ts).
const TYPING_BAR: f32 = 28.0;

#[derive(Default)]
struct ChatState {
    panes: HashMap<Uuid, PaneState>,
    composers: HashMap<Uuid, ComposerState>,
    searches: HashMap<Uuid, search::SearchState>,
    /// A message shown in its context, per conversation.
    contexts: HashMap<Uuid, context::ContextState>,
    picker: emoji::PickerState,
    gif: gif::GifState,
    requests: Vec<ChatRequest>,
    bootstrapped: bool,
    /// The DM page shown last and the frame it was shown in.
    dm_shown: Option<(Uuid, u64)>,
    /// The DM the page fetched in this opening, and the account data's
    /// epoch it asked in.
    dm_asked: Option<(Uuid, u64)>,
    /// The account data's epoch the GIF status was asked in, and when that
    /// ask was seen to fail.
    gifs_asked: Option<(u64, Option<std::time::Instant>)>,
    /// The conversation shown last and the frame it was shown in.
    shown: Option<(Uuid, u64)>,
    /// The signed-in account all of this belongs to.
    account: Option<Uuid>,
    /// A message to show when its conversation opens next (the overview's
    /// "Geteilt"), per conversation.
    /// channel → the message to open at, and when it was asked for.
    jumps: HashMap<Uuid, (Uuid, std::time::Instant)>,
    /// The channel a message link asked for that this account does not
    /// see, and the frame its notice was shown in.
    denied: Option<(Uuid, u64)>,
    /// The invite cards' previews and joins (GEL-310).
    invites: invite_card::Invites,
}

fn chat_state(ctx: &egui::Context) -> Arc<Mutex<ChatState>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::unique("gelabber-chat-state"), || {
            Arc::new(Mutex::new(ChatState::default()))
        })
        .clone()
    })
}

/// The workspace data the chat needs: started once, like the shell does.
fn ensure_workspace(client: &Client, chat: &mut ChatState) {
    if !chat.bootstrapped {
        chat.bootstrapped = true;
        // The client core keeps its own session: restoring it also loads
        // the workspace (and starts the gateway).
        let (unknown, idle) = client.with_state(|s| {
            (
                s.session == gelabber_client::Session::Unknown && s.op("session").is_none(),
                !s.bootstrapped && s.op("bootstrap").is_none(),
            )
        });
        if unknown {
            client.restore_session();
        } else if idle {
            client.bootstrap();
        }
    }
    let (epoch, unknown, failed) = client.with_state(|s| {
        let unknown = s.gifs.is_none();
        (
            s.epoch(),
            unknown && s.op("gifs").is_none(),
            unknown && matches!(s.op("gifs"), Some(gelabber_client::OpState::Failed(_))),
        )
    });
    if ask_gifs(
        &mut chat.gifs_asked,
        epoch,
        unknown,
        failed,
        std::time::Instant::now(),
    ) {
        client.load_gif_status();
    }
}

/// A failed GIF status is asked for again after this long.
const GIFS_RETRY: std::time::Duration = std::time::Duration::from_secs(30);
/// How long a request to open a channel at a message waits for its page
/// (`messageJump.ts`'s `JUMP_TTL_MS`).
const JUMP_TTL: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether to ask for the GIF status (the composer's GIF button): once per
/// account data (a sign-in drops it), and again a while after a failure.
fn ask_gifs(
    asked: &mut Option<(u64, Option<std::time::Instant>)>,
    epoch: u64,
    unknown: bool,
    failed: bool,
    now: std::time::Instant,
) -> bool {
    match asked {
        Some((e, failed_at)) if *e == epoch => {
            if !failed {
                *failed_at = None;
                return false;
            }
            match failed_at {
                None => {
                    *failed_at = Some(now);
                    false
                }
                Some(at) if now.duration_since(*at) >= GIFS_RETRY => {
                    *failed_at = None;
                    true
                }
                Some(_) => false,
            }
        }
        _ if unknown || failed => {
            *asked = Some((epoch, None));
            true
        }
        _ => false,
    }
}

/// Another account signed in: the chat's drafts, files, hits and lists of
/// the one before are dropped, not shown to it or stored as its own.
pub fn switch_account(ctx: &egui::Context, user: Uuid) {
    let state = chat_state(ctx);
    let mut chat = state.lock();
    if chat.account != Some(user) {
        // A message link opened before any account was known is the
        // first one's.
        let jumps = if chat.account.is_none() {
            std::mem::take(&mut chat.jumps)
        } else {
            HashMap::new()
        };
        *chat = ChatState {
            account: Some(user),
            jumps,
            ..ChatState::default()
        };
    }
}

/// The unsent texts per conversation (messages/drafts.ts keeps them across
/// restarts; the desktop app stores them).
pub fn drafts(ctx: &egui::Context) -> HashMap<Uuid, String> {
    chat_state(ctx)
        .lock()
        .composers
        .iter()
        .filter(|(_, c)| !c.draft.is_empty())
        .map(|(id, c)| (*id, c.draft.clone()))
        .collect()
}

/// The conversations with an unsent draft (`hasDraft`: text beyond
/// whitespace, or files), for the sidebars' pencil.
pub fn with_drafts(ctx: &egui::Context) -> std::collections::HashSet<Uuid> {
    chat_state(ctx)
        .lock()
        .composers
        .iter()
        .filter(|(_, c)| !c.draft.trim().is_empty() || !c.files.is_empty())
        .map(|(id, _)| *id)
        .collect()
}

/// Puts stored texts back where this run has none yet.
pub fn restore_drafts(ctx: &egui::Context, drafts: HashMap<Uuid, String>) {
    let state = chat_state(ctx);
    let mut chat = state.lock();
    for (channel, text) in drafts {
        let composer = chat.composers.entry(channel).or_default();
        if composer.draft.is_empty() {
            composer.draft = text;
        }
    }
}

/// What the chat asks the rest of the app to open: dialogs it does not own.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatRequest {
    /// The header's bell (`NotificationSettingsDialog`).
    Notifications {
        channel: Uuid,
        server: Option<Uuid>,
        name: String,
    },
    /// The DM header's person (`UserProfileDialog`).
    Profile { user: Uuid },
}

/// Opens `channel` at `message` when its page shows next: a loaded
/// message is scrolled to, one that is not opens in its context (`jumpTo`).
pub fn open_at(ctx: &egui::Context, channel: Uuid, message: Uuid) {
    chat_state(ctx)
        .lock()
        .jumps
        .insert(channel, (message, std::time::Instant::now()));
}

/// Whether the page of `channel`, which the server does not list, says
/// "Kein Zugriff": a message link asked for it, in this opening.
fn denied(chat: &mut ChatState, channel: Uuid, frame: u64) -> bool {
    let fresh = chat
        .jumps
        .remove(&channel)
        .is_some_and(|(_, at)| at.elapsed() < JUMP_TTL);
    let kept = chat
        .denied
        .is_some_and(|(c, f)| c == channel && f + 1 >= frame);
    let shown = fresh || kept;
    chat.denied = shown.then_some((channel, frame));
    shown
}

/// Whether a request to open `channel` at a message waits (`peekMessageJump`):
/// a voice channel's chat opens for it.
pub fn jump_pending(ctx: &egui::Context, channel: Uuid) -> bool {
    chat_state(ctx)
        .lock()
        .jumps
        .get(&channel)
        .is_some_and(|(_, at)| at.elapsed() < JUMP_TTL)
}

/// Requests since the last call, for whoever draws those dialogs.
pub fn take_requests(ctx: &egui::Context) -> Vec<ChatRequest> {
    std::mem::take(&mut chat_state(ctx).lock().requests)
}

/// What differs between a server channel and a DM.
struct Conversation {
    channel: Uuid,
    server: Option<Uuid>,
    title: String,
    /// `#` or `@`.
    mention: char,
    start: Start,
    can_send: bool,
    can_send_files: bool,
    can_moderate: bool,
    can_everyone: bool,
    members: Vec<Member>,
    peer: Option<(String, Option<String>, Presence)>,
    muted: bool,
    /// Who the `@…` suggestions offer: `members`, or in a channel limited
    /// to roles only who can read it. Names in messages still resolve
    /// against every member.
    mentionable: Vec<Member>,
    /// Limited to roles: the header's lock.
    limited: bool,
    /// A DM that is still a message request (#563): its bar or note.
    request: Option<gelabber_client::DirectMessage>,
    /// A DM the user blocks (#565): its bar instead of the composer.
    closed: Option<gelabber_client::DirectMessage>,
    /// The chat of a voice channel (GEL-211), and whether it stands beside
    /// the stage (`true`) or in its place.
    voice_chat: Option<bool>,
}

/// A server text channel: header and body, drawn into `ui.max_rect()`.
pub fn channel_page(ui: &mut Ui, app: &mut AppCtx, server: Uuid, channel: Uuid) {
    server_conversation(ui, app, server, channel, None);
}

/// The chat of a voice channel (GEL-211, components/VoiceChat.tsx), drawn
/// into `ui.max_rect()`: beside the stage (`column`) or in its place.
/// Whether its close button was pressed.
pub fn voice_chat(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    channel: Uuid,
    column: bool,
) -> bool {
    server_conversation(ui, app, server, channel, Some(column))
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
    let conversation = app.client.with_state(|s| {
        let detail = s.detail(server)?;
        let ch = detail
            .channels
            .iter()
            .find(|c| c.id == channel && c.kind == kind);
        let can = |p| detail.server.can(p);
        Some(ch.map(|ch| {
            Conversation {
                channel,
                server: Some(server),
                title: ch.name.clone(),
                mention: '#',
                start: if voice_chat.is_some() {
                    Start::VoiceChat(ch.name.clone())
                } else {
                    Start::Channel(ch.name.clone())
                },
                can_send: can(Permission::SendMessages),
                can_send_files: can(Permission::SendFiles),
                can_moderate: can(Permission::ManageMessages),
                can_everyone: can(Permission::MentionEveryone),
                members: detail
                    .members
                    .iter()
                    .map(|m| Member {
                        id: m.user_id,
                        name: m.name.clone(),
                    })
                    .collect(),
                peer: None,
                muted: s.read.get(&channel).is_some_and(|r| r.is_muted(now)),
                mentionable: crate::screens::shell::access::members_who_see(detail, ch)
                    .into_iter()
                    .map(|m| Member {
                        id: m.user_id,
                        name: m.name.clone(),
                    })
                    .collect(),
                limited: ch.limited,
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

/// A DM conversation: header and body, drawn into `ui.max_rect()`.
pub fn dm_page(ui: &mut Ui, app: &mut AppCtx, channel: Uuid) {
    let chat = chat_state(ui.ctx());
    ensure_workspace(app.client, &mut chat.lock());
    let now = app.client.http().server_now();
    let found = app.client.with_state(|s| {
        let dm = s.dm(channel)?;
        let me = s.me();
        let presence = crate::screens::shell::common::presence(s.presence_of(channel, dm.peer.id));
        let mut members = vec![Member {
            id: dm.peer.id,
            name: dm.peer.name.clone(),
        }];
        if let Some(me) = me {
            members.push(Member {
                id: me.id,
                name: me.name.clone(),
            });
        }
        Some(Conversation {
            channel,
            server: None,
            title: dm.peer.name.clone(),
            mention: '@',
            start: Start::Dm {
                name: dm.peer.name.clone(),
                avatar: dm.peer.avatar_url.clone(),
            },
            can_send: !dm.blocked,
            can_send_files: dm.request.is_none(),
            can_moderate: false,
            can_everyone: false,
            mentionable: members.clone(),
            members,
            peer: Some((dm.peer.name.clone(), dm.peer.avatar_url.clone(), presence)),
            muted: s.read.get(&channel).is_some_and(|r| r.is_muted(now)),
            limited: false,
            request: dm.request.is_some().then(|| dm.clone()),
            closed: dm.blocked.then(|| dm.clone()),
            voice_chat: None,
        })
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
            show_conversation(ui, app, c);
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
}

/// Whether the close button of a voice channel's chat was pressed.
fn show_conversation(ui: &mut Ui, app: &mut AppCtx, conv: Conversation) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let page = ui.max_rect();
    ui.painter().rect_filled(page, 0.0, c.bg);
    let chat = chat_state(ui.ctx());
    let mut chat = chat.lock();
    let chat = &mut *chat;
    let channel = conv.channel;
    let client = app.client;
    // Opening a conversation starts its list afresh (the web remounts the
    // pane): at the end or the first unread row, no menu, no edit.
    let frame = ui.ctx().cumulative_frame_nr();
    let fresh = chat
        .shown
        .is_none_or(|(c, f)| c != channel || f + 1 < frame);
    if fresh {
        chat.panes.insert(channel, PaneState::default());
        chat.contexts.remove(&channel);
        // So do the search and its hits.
        chat.searches.remove(&channel);
        // The composer's pickers close with the page that had them, as on
        // the web (a route change, back with Alt+←); the draft stays.
        if let Some(composer) = chat.composers.get_mut(&channel) {
            composer.emoji_open = false;
            composer.gif_open = false;
            // The note on files left out goes with the page, as on the
            // web, where the composer is mounted afresh (GEL-8).
            composer.set_file_error(None);
        }
        // Opened, the conversation takes what is typed next (GEL-143).
        chat.composers.entry(channel).or_default().open_focus = true;
        chat.picker = Default::default();
        chat.gif = Default::default();
    }
    chat.shown = Some((channel, frame));
    // A request no page took up in time is dropped, as on the web: a
    // later visit opens as usual. A link within the open conversation
    // leaves a way back.
    if let Some((id, at)) = chat.jumps.remove(&channel)
        && at.elapsed() < JUMP_TTL
    {
        let from = (!fresh).then(|| here(chat, channel, ui.input(|i| i.time)));
        jump_to(chat, client, channel, id, from);
    }
    let me = client
        .with_state(|s| s.me().map(|u| u.id))
        .unwrap_or_default();
    let names: HashMap<String, String> = conv
        .members
        .iter()
        .map(|m| (m.id.to_string(), m.name.clone()))
        .collect();
    let gifs =
        composer::Gifs::from_enabled(client.with_state(|s| s.gifs.as_ref().map(|g| g.enabled)));
    let unsent = client.with_state(|s| {
        s.messages(channel)
            .map_or(0, |h| h.pending.iter().filter(|p| p.stopped()).count())
    });

    // Header.
    let search_state = chat.searches.entry(channel).or_default();
    search_state.settle();
    let title = match &conv.peer {
        Some((name, avatar, presence)) => header::Title::Dm {
            name,
            avatar: avatar.as_deref(),
            presence: *presence,
        },
        None => match conv.voice_chat {
            Some(column) => header::Title::VoiceChat {
                name: &conv.title,
                column,
            },
            None => header::Title::Channel {
                name: &conv.title,
                voice: false,
                limited: conv.limited,
            },
        },
    };
    let head = header::show(
        ui,
        page,
        channel,
        title,
        // Beside a voice channel's chat the stage's header has the toggle.
        conv.server.is_some() && conv.voice_chat.is_none(),
        conv.muted,
        &mut search_state.text,
        app.images,
    );
    if head.search_changed {
        search_state.changed(ui.input(|i| i.time));
    }
    if head.bell_clicked {
        chat.requests.push(ChatRequest::Notifications {
            channel,
            server: conv.server,
            // A voice channel's notifications are those of its chat.
            name: if conv.server.is_some() && conv.voice_chat.is_none() {
                format!("#{}", conv.title)
            } else {
                conv.title.clone()
            },
        });
    }
    if head.peer_clicked
        && let Some(peer) = conv.members.first()
    {
        chat.requests.push(ChatRequest::Profile { user: peer.id });
    }

    // Who is live on the server: a pill in the header, on a narrow window
    // a strip under it (ChannelPage.tsx `LiveHint`).
    let mut top = page.top() + header::HEIGHT;
    // The stage's header has the pill of a voice channel.
    if let Some(server) = conv.server.filter(|_| conv.voice_chat.is_none()) {
        let narrow = crate::screens::voice::hint::narrow(ui.ctx());
        if !narrow {
            crate::screens::voice::hint::pill_right(
                ui,
                app,
                server,
                head.search_left - 10.0,
                head.mid,
                head.title_right + 10.0,
            );
        } else {
            let h = crate::screens::voice::hint::strip_height(app, server);
            let strip = Rect::from_min_size(pos2(page.left(), top), vec2(page.width(), h));
            crate::screens::voice::hint::strip(ui, app, server, strip);
            if h > 0.0 {
                // A new message's toast starts under it (GEL-513).
                crate::screens::shell::top_notices::report(ui.ctx(), "gelabber-live-hint", strip);
            }
            top += h;
        }
    }
    // "Lesestatus nicht gespeichert." with its retry (MessagePane.tsx).
    let read_failed = client.with_state(|s| s.messages(channel).is_some_and(|h| h.read_failed));
    if read_failed {
        let r = Rect::from_min_size(
            pos2(page.left() + 16.0, top + 8.0),
            vec2(page.width() - 32.0, 30.0),
        );
        if notice::inline_notice(ui, r, texts::pane_read_not_saved(), common::try_again()) {
            client.mark_read(channel);
        }
        top = r.bottom();
    }

    // The voice chat's narrow column beside the stage has the web's insets
    // there (design review F12): rows 16 in, the composer 12 from its sides
    // and its bottom.
    let column = conv.voice_chat == Some(true);
    // The composer's field is 16 in from its pane: a pane 4 wider on each
    // side (clipped to the column) puts it 12 in.
    let composer_inset = if column { -4.0 } else { 0.0 };
    // Composer height first: the list gives way to it.
    let composer_input = ComposerInput {
        channel,
        // "Nachricht an Lounge": a voice channel has no `#`.
        placeholder: if conv.voice_chat.is_some() {
            conv.title.clone()
        } else {
            format!("{}{}", conv.mention, conv.title)
        },
        voice: conv.voice_chat.is_some(),
        bottom: if column { 12.0 } else { composer::BOTTOM },
        can_send: conv.can_send,
        can_send_files: conv.can_send_files,
        gifs,
        members: &conv.members,
        me: Some(me),
        keywords: conv.server.is_some() && conv.can_everyone,
        unsent,
        mentionable: &conv.mentionable,
        page_height: page.height(),
    };
    let composer_state = chat.composers.entry(channel).or_default();
    // A message request (#563): the peer's waits for an answer in a bar
    // instead of the composer; the user's own says what may still go.
    let incoming = conv
        .request
        .as_ref()
        .filter(|dm| dm.request.is_some_and(|r| r.incoming));
    let note = conv
        .request
        .as_ref()
        .and_then(crate::screens::shell::friends::outgoing_note)
        .map(|note| {
            let block = crate::text::Block::wrapped(
                ui,
                &note,
                crate::text::META.line_height(1.5),
                c.muted,
                page.width() - 32.0,
            );
            (block, note)
        });
    let note_h = note.as_ref().map_or(0.0, |(b, _)| b.height() + 8.0);
    let composer_h = if incoming.is_some() || conv.closed.is_some() {
        crate::screens::shell::friends::BAR_HEIGHT
    } else {
        composer::height(
            ui.ctx(),
            composer_state,
            &composer_input,
            page.width() - 2.0 * composer_inset,
        ) + note_h
    };
    // `.lr-toast-space` between the typing bar and the composer.
    let toasts = crate::toasts::space(ui.ctx());
    let room = toasts + toasts.min(12.0);
    let list_rect = Rect::from_min_max(
        pos2(page.left(), top),
        pos2(page.right(), page.bottom() - composer_h - room - TYPING_BAR),
    );
    let typing_rect = Rect::from_min_size(
        pos2(page.left(), list_rect.bottom()),
        vec2(page.width(), TYPING_BAR),
    );

    let pad_x = if column {
        row::PAD_X_COLUMN
    } else {
        row::PAD_X
    };
    // The list, or the search hits over it.
    let now = client.http().server_now();
    let pane_state = chat.panes.entry(channel).or_default();
    settle_edit(pane_state, client, &conv);
    let searching = chat
        .searches
        .get_mut(&channel)
        .is_some_and(|s| s.active(ui.input(|i| i.time)));
    // A hit's context holds while its query is typed; a reply's while no
    // search runs (MessageSearch `opened`, MessagePane `contextTarget`).
    let typed = chat
        .searches
        .get(&channel)
        .map(|s| s.text.trim().to_owned())
        .unwrap_or_default();
    if chat
        .contexts
        .get(&channel)
        .is_some_and(|x| x.query.as_ref().is_some_and(|q| *q != typed))
    {
        chat.contexts.remove(&channel);
    }
    let in_context = chat
        .contexts
        .get(&channel)
        .is_some_and(|x| x.query.is_some() == searching);
    let mut list_actions = Vec::new();
    let mut context_actions = Vec::new();
    if in_context {
        let state = client.state();
        let input = ListInput {
            channel,
            state: &state,
            me,
            names: &names,
            can_send: conv.can_send,
            can_moderate: conv.can_moderate,
            start: conv.start.clone(),
            now,
            images: app.images,
            http: client.http(),
            client,
            invites: &chat.invites,
            fold: conv.server.is_some(),
            // A context's rows have no bar.
            quick: &[],
            shift: false,
            mentionable: &conv.mentionable,
            keywords: conv.server.is_some() && conv.can_everyone,
            pad_x,
        };
        let view = chat.contexts.get_mut(&channel).expect("context state");
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
        child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        let revealed = chat
            .panes
            .get(&channel)
            .map(|p| p.revealed.clone())
            .unwrap_or_default();
        let back = chat.panes.get(&channel).is_some_and(|p| !p.back.is_empty());
        context_actions = context::show(
            &mut child, list_rect, client, channel, view, &input, &revealed, back,
        );
    } else if searching {
        let s = chat.searches.get_mut(&channel).expect("search state");
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
        child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        match search::show(&mut child, list_rect, client, channel, s, &names, me, now) {
            Some(search::SearchAction::Close) => {
                s.text.clear();
                ui.memory_mut(|m| m.request_focus(header::search_id(channel)));
            }
            // A hit always opens in its context.
            Some(search::SearchAction::Open(id)) => {
                let query = s.text.trim().to_owned();
                chat.contexts
                    .insert(channel, context::ContextState::new(id, Some(query)));
            }
            None => {}
        }
    } else {
        let quick = pane_quick(ui.ctx(), me, pane_state);
        // As on the web, not while a message's menu is open.
        let shift = ui.input(|i| i.modifiers.shift) && pane_state.menu.is_none();
        let state = client.state();
        let input = ListInput {
            channel,
            state: &state,
            me,
            names: &names,
            can_send: conv.can_send,
            can_moderate: conv.can_moderate,
            start: conv.start.clone(),
            now,
            images: app.images,
            http: client.http(),
            client,
            invites: &chat.invites,
            fold: conv.server.is_some(),
            quick: &quick,
            shift,
            mentionable: &conv.mentionable,
            keywords: conv.server.is_some() && conv.can_everyone,
            pad_x,
        };
        list_actions = pane::show(ui, list_rect, &input, pane_state);
    }

    // Typing bar.
    let typing = client.with_state(|s| s.typing_text(channel, std::time::Instant::now()));
    paint_typing(ui, typing_rect, &typing);
    // The floating Live ends above it, clear of the toasts under it, and
    // hands its focus to the composer when it goes (GEL-147).
    let composer_field =
        (incoming.is_none() && conv.closed.is_none()).then(|| composer::edit_id(channel));
    crate::screens::voice::floating::set_floor(ui.ctx(), typing_rect.top(), composer_field);

    // Composer.
    let composer_rect = Rect::from_min_max(pos2(page.left(), page.bottom() - composer_h), page.max);
    let composer_state = chat.composers.entry(channel).or_default();
    let composer_actions = match (&conv.closed, incoming) {
        (Some(dm), _) => {
            crate::screens::shell::blocks::closed_bar(ui, app, composer_rect, dm);
            Vec::new()
        }
        (None, Some(dm)) => {
            crate::screens::shell::friends::incoming_bar(ui, app, composer_rect, dm);
            Vec::new()
        }
        (None, None) => {
            if let Some((note, text)) = &note {
                let rect = Rect::from_min_size(composer_rect.min, vec2(page.width(), note_h));
                ui.painter().rect_filled(rect, 0.0, c.bg);
                // `role="status"`: screen readers hear the count change.
                let response = ui.interact(
                    rect,
                    egui::Id::unique("gelabber-request-note"),
                    egui::Sense::hover(),
                );
                crate::widgets::announce(&response, egui::Role::Status, text);
                note.paint(
                    ui.painter(),
                    pos2(composer_rect.left() + 16.0, composer_rect.top() + 4.0),
                );
            }
            composer::show(
                ui,
                composer_rect.shrink2(vec2(composer_inset, 0.0)),
                composer_state,
                &composer_input,
            )
        }
    };
    // `.lr-message-pane.is-drop-target`: a dashed accent outline 6px inside.
    if composer::dropping(ui.ctx(), &composer_input) {
        let r = page.shrink(6.0 + 1.0);
        let stroke = egui::Stroke::new(2.0, Theme::of(ui.ctx()).c.accent.gamma_multiply(0.7));
        let corners = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        ui.painter()
            .extend(egui::Shape::dashed_line(&corners, stroke, 6.0, 6.0));
    }

    // The rows' requests, now that the state lock is released.
    for action in context_actions {
        match action {
            context::ContextAction::Hits => {
                chat.contexts.remove(&channel);
            }
            context::ContextAction::Chat => {
                chat.contexts.remove(&channel);
                if let Some(s) = chat.searches.get_mut(&channel)
                    && !s.text.is_empty()
                {
                    s.text.clear();
                    ui.memory_mut(|m| m.request_focus(header::search_id(channel)));
                }
            }
            context::ContextAction::Latest => {
                chat.contexts.remove(&channel);
                chat.panes.entry(channel).or_default().go_latest();
            }
            context::ContextAction::Back => go_back(chat, client, channel),
            context::ContextAction::Join(id, offset) => {
                chat.contexts.remove(&channel);
                chat.panes.entry(channel).or_default().place_at = Some((id, offset));
            }
            context::ContextAction::Row(RowAction::JumpTo(id)) => {
                let from = chat
                    .contexts
                    .get(&channel)
                    .map(context::ContextState::place);
                jump_to(chat, client, channel, id, from);
            }
            context::ContextAction::Row(row) => list_actions.push(ListAction::Row(row)),
        }
    }
    for text in attachments::take_download_errors(ui.ctx()) {
        app.toasts.error(text);
    }
    // An invite card's join: the server opens, as from the invite page.
    for joined in chat.invites.take_joined() {
        match joined {
            invite_card::Joined::Open(server) => {
                client.refresh_servers();
                app.nav.navigate(&format!("/s/{server}"));
            }
            invite_card::Joined::Refused(text) => app.toasts.error(text),
        }
    }
    let now_t = ui.input(|i| i.time);
    for action in list_actions {
        match action {
            ListAction::LoadOlder => client.load_older(channel),
            ListAction::MarkRead => {
                if ui.ctx().input(|i| i.focused) {
                    client.mark_read(channel);
                }
            }
            ListAction::MarkReadNow => client.mark_read(channel),
            ListAction::Reload => client.reload_channel(channel),
            ListAction::Row(RowAction::JumpTo(id)) => {
                let from = chat.panes.get(&channel).map(PaneState::place);
                jump_to(chat, client, channel, id, from);
            }
            ListAction::Back => go_back(chat, client, channel),
            ListAction::Row(RowAction::Invite(action)) => match action {
                invite_card::InviteAction::Join(code) => chat.invites.join(client, &code),
                invite_card::InviteAction::Open(server) => {
                    app.nav.navigate(&format!("/s/{server}"));
                }
            },
            ListAction::Row(action) => {
                let pane_state = chat.panes.entry(channel).or_default();
                let composer_state = chat.composers.entry(channel).or_default();
                row_action(ui, app, &conv, pane_state, composer_state, action, now_t);
            }
        }
    }
    let pane_state = chat.panes.entry(channel).or_default();
    let composer_state = chat.composers.entry(channel).or_default();
    for action in composer_actions {
        match action {
            ComposerAction::Send { text, reply, files } => {
                if files.is_empty() {
                    client.send_message(channel, &text, reply);
                } else {
                    client.send_files(channel, &text, files, reply);
                }
                pane_state.go_latest();
                if chat
                    .contexts
                    .get(&channel)
                    .is_some_and(|x| x.query.is_none())
                {
                    chat.contexts.remove(&channel);
                }
            }
            ComposerAction::Typing(text) => client.typing_input(channel, &text),
            ComposerAction::StopTyping => client.stop_typing(),
            ComposerAction::EditLast => {
                let last = client.with_state(|s| {
                    s.messages(channel).and_then(|h| {
                        h.messages
                            .iter()
                            .rev()
                            .find(|m| m.author.id == me && m.gif.is_none())
                            .map(|m| (m.id, m.content.clone()))
                    })
                });
                if let Some((id, content)) = last
                    && conv.can_send
                {
                    pane_state.start_edit(id, mentions::from_wire(&content, &conv.members));
                    pane_state.focus = Some(id);
                }
            }
            ComposerAction::ShowUnsent => {
                let first = client.with_state(|s| {
                    s.messages(channel)
                        .and_then(|h| h.pending.iter().find(|p| p.stopped()).map(|p| p.nonce))
                });
                if let Some(id) = first {
                    pane_state.focus = Some(id);
                }
            }
        }
    }
    let _ = composer_state;

    let overlay_open = pane_state.menu.is_some()
        || pane_state.lightbox.is_some()
        || pane_state.alt.is_some()
        || chat.composers.get(&channel).is_some_and(|c| c.alt.is_some())
        || chat.composers.get(&channel).is_some_and(|c| c.gif_open)
        || pane_state.picker.is_some()
        || pane_state.edit_ui.emoji_open
        || pane_state.confirm_delete.is_some()
        || chat.composers.get(&channel).is_some_and(|c| c.emoji_open)
        // A dialog over the page (quick switcher, profile…) owns Esc.
        || ui.ctx().memory(|m| m.top_modal_layer().is_some())
        // So does a menu or popover, also one drawn after the page (the
        // call bar's), as Popover.tsx stops the key on the web.
        || crate::widgets::popover::any_open(ui.ctx());
    overlays(ui, app, &conv, chat, me);
    // Esc in a voice channel's empty composer goes back to the stage
    // (design review F8): covering it, the chat closes; beside it, the
    // focus goes to the stage's Chat button. A draft, a file or a reply
    // keep Esc for the composer.
    let mut leave = false;
    if let Some(column) = conv.voice_chat
        && !overlay_open
    {
        let edit_id = egui::Id::unique(("gelabber-composer", channel));
        let was_in = ui.memory(|m| m.has_focus(edit_id) || m.had_focus_last_frame(edit_id));
        let empty = chat.composers.get(&channel).is_none_or(|c| {
            c.draft.is_empty() && c.files.is_empty() && c.reply.is_none() && c.file_error.is_none()
        });
        if was_in
            && empty
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if column {
                let toggle = crate::screens::voice::chat::toggle_id();
                ui.memory_mut(|m| m.request_focus(toggle));
            } else {
                leave = true;
            }
        }
    }
    // Esc nobody else used marks the conversation read; Shift+Esc the server.
    // Not while the search hits are shown, as on the web.
    if !overlay_open && !searching {
        let (esc, shift) = ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Escape) {
                (true, true)
            } else {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    false,
                )
            }
        });
        if esc {
            match (shift, conv.server) {
                (true, Some(server)) => client.mark_server_read(server),
                _ => client.mark_read(channel),
            }
            if let Some(pane) = chat.panes.get_mut(&channel) {
                pane.unread_count = None;
            }
        }
    }
    head.close_clicked || leave
}

/// Why the edit `draft` of `id` cannot be saved (`validateContent`); an
/// emptied text is fine while the message keeps files.
fn edit_error(
    client: &Client,
    conv: &Conversation,
    id: Uuid,
    draft: &str,
    picked: &HashMap<String, Uuid>,
) -> Option<String> {
    let files = client.with_state(|s| {
        s.find_message(id)
            .is_some_and(|m| !m.attachments.is_empty())
    });
    if draft.is_empty() && files {
        return None;
    }
    let wire = mentions::to_wire(draft, &conv.members, picked);
    composer::validate_content(&wire).map(|code| crate::rules::field_message("content", code))
}

/// The editor's error for this frame, and an edit on its way: saved, it is
/// forgotten; turned down, the editor opens again with what was typed.
fn settle_edit(pane: &mut PaneState, client: &Client, conv: &Conversation) {
    if let Some((id, typed, wire, failures)) = pane.saving.clone() {
        let (failed, saved) = client.with_state(|s| {
            (
                s.failures(&format!("edit:{id}")) != failures,
                s.find_message(id).is_none_or(|m| m.content == wire),
            )
        });
        if failed {
            pane.saving = None;
            if pane.editing.is_none() {
                pane.start_edit(id, typed);
                pane.edit_ui.picked = std::mem::take(&mut pane.saving_picked);
            }
        } else if saved {
            pane.saving = None;
        }
    }
    pane.edit_error = pane
        .editing
        .as_ref()
        .and_then(|(id, draft)| edit_error(client, conv, *id, draft, &pane.edit_ui.picked));
}

/// A link in a message: a page of this instance opens in the app
/// (GEL-310), any other address in the system's browser.
fn open_message_link(ctx: &egui::Context, app: &mut AppCtx, href: &str) {
    match crate::links::in_app(app.client.http().base(), href) {
        Some(path) => app.nav.navigate(&path),
        None => crate::platform::open_link(ctx, href),
    }
}

/// The address of a message: its conversation's with `?m=`.
fn message_path(conv: &Conversation, message: Uuid) -> String {
    let route = match conv.server {
        Some(server) => crate::route::Route::Channel(server, conv.channel),
        None => crate::route::Route::Dm(conv.channel),
    };
    format!("{}?m={message}", route.path())
}

/// Where the reader is in the conversation: in the context shown, or in
/// the list.
fn here(chat: &mut ChatState, channel: Uuid, now: f64) -> place::Place {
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

/// `jumpTo`: the search closes; a loaded message is scrolled to, one that
/// is not opens in its context. `from`, where the reader was, is where
/// "Zurück zur vorherigen Stelle" goes back to.
fn jump_to(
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
fn go_back(chat: &mut ChatState, client: &Client, channel: Uuid) {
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

fn row_action(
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
        RowAction::Picker(id) => pane.picker = Some(id),
        RowAction::Reply(id) => {
            let author = client.with_state(|s| s.find_message(id).map(|m| m.author.name.clone()));
            if let Some(author) = author {
                composer.reply = Some((id, author));
                composer.focus = true;
            }
        }
        RowAction::StartEdit(id) => {
            let content = client.with_state(|s| s.find_message(id).map(|m| m.content.clone()));
            if let Some(content) = content {
                pane.start_edit(id, mentions::from_wire(&content, &conv.members));
                // Back to the edit button afterwards (GEL-401).
                pane.keys.edit_opened(ui.ctx(), id);
            }
        }
        RowAction::Menu(id, anchor, target) => {
            pane.menu = if pane.menu.is_some_and(|(m, _)| m == id) {
                None
            } else {
                Some((id, anchor))
            };
            pane.menu_target = target;
        }
        // The bar's "Löschen" (Shift on my own message), as the menu's.
        RowAction::Delete(id, skip) => {
            if skip {
                client.delete_message(id);
            } else {
                pane.confirm_delete = Some(id);
            }
        }
        // Taken before the rows' actions get here.
        RowAction::JumpTo(_) | RowAction::Invite(_) => {}
        RowAction::Content(id, content) => match content {
            ContentAction::OpenLink(href) => open_message_link(ui.ctx(), app, &href),
            ContentAction::RevealSpoiler(n) => {
                pane.revealed.entry(id).or_default().insert(n);
            }
            ContentAction::CopyCode(n, text) => {
                let copied = clipboard::copy(ui.ctx(), &text);
                pane.copied = Some((id, n, copied, now_t));
            }
        },
        RowAction::Media(media) => match media {
            attachments::MediaAction::Open(url, name) => {
                pane.lightbox = Some(attachments::Lightbox::single(url, name));
            }
            attachments::MediaAction::Gallery(items, index) => {
                pane.lightbox = Some(attachments::Lightbox::new(items, index));
            }
            attachments::MediaAction::EditAlt {
                message,
                attachment,
                name,
                text,
            } => {
                pane.alt = Some(alt_text::AltDialog::new(
                    alt_text::AltTarget::Sent {
                        message,
                        attachment,
                    },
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
                crate::platform::open_link(ui.ctx(), &full);
            }
            attachments::MediaAction::Download { url, name } => {
                attachments::download(ui.ctx(), client, &url, &name);
            }
        },
        RowAction::Retry(nonce) => client.retry_send(conv.channel, nonce),
        RowAction::Discard(nonce) => client.discard_pending(conv.channel, nonce),
        RowAction::Cancel(nonce) => client.cancel_queued(conv.channel, nonce),
        RowAction::TakeBack(nonce) => {
            let content = client.with_state(|s| {
                s.messages(conv.channel).and_then(|h| {
                    h.pending
                        .iter()
                        .find(|p| p.nonce == nonce)
                        .map(|p| (p.content.clone(), p.files.clone()))
                })
            });
            if let Some((text, files)) = content {
                let text = mentions::from_wire(&text, &conv.members);
                composer.draft = if composer.draft.trim().is_empty() {
                    text
                } else {
                    format!("{}\n{text}", composer.draft)
                };
                composer.files.extend(files);
                composer.focus = true;
                client.discard_pending(conv.channel, nonce);
            }
        }
        RowAction::SaveEdit(id) => {
            let valid = pane.editing.as_ref().is_some_and(|(_, draft)| {
                edit_error(client, conv, id, draft, &pane.edit_ui.picked).is_none()
            });
            if valid && let Some((_, draft)) = pane.editing.take() {
                pane.keys.edit_closed(id);
                let wire = mentions::to_wire(&draft, &conv.members, &pane.edit_ui.picked);
                let failures = client.with_state(|s| s.failures(&format!("edit:{id}")));
                // Kept until the server has it: turned down, the editor
                // opens again with what was typed.
                pane.saving = Some((id, draft, wire.clone(), failures));
                pane.saving_picked = std::mem::take(&mut pane.edit_ui.picked);
                client.edit_message(id, &wire);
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

/// Consumes `key` pressed without any modifier. egui's `consume_key`
/// ignores an extra Shift, so Shift+Enter would send instead of breaking the line.
fn consume_plain(input: &mut egui::InputState, key: egui::Key) -> bool {
    let before = input.events.len();
    input.events.retain(|event| {
        !matches!(
            event,
            egui::Event::Key { key: k, modifiers, pressed: true, .. }
                if *k == key && modifiers.matches_exact(egui::Modifiers::NONE)
        )
    });
    input.events.len() != before
}

fn paint_typing(ui: &Ui, rect: Rect, text: &str) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect_filled(rect, 0.0, c.bg);
    if text.is_empty() {
        return;
    }
    let t = ui.input(|i| i.time) as f32;
    let mut x = rect.left() + 22.0;
    for i in 0..3 {
        // 1.2s: 0.35 → 1 and 2px up at 30%, staggered by 0.15s.
        let phase = ((t - i as f32 * 0.15) / 1.2).rem_euclid(1.0);
        let k = if phase < 0.3 {
            phase / 0.3
        } else if phase < 0.6 {
            1.0 - (phase - 0.3) / 0.3
        } else {
            0.0
        };
        let alpha = 0.35 + 0.65 * k;
        ui.painter().circle_filled(
            pos2(x + 2.0, rect.center().y - 2.0 * k),
            2.0,
            c.muted.gamma_multiply(alpha),
        );
        x += 7.0;
    }
    x += 7.0 - 3.0;
    let mut job = crate::text::job(
        text,
        TextStyle::new(12.0, 400.0, 1.5),
        c.muted,
        Some(rect.right() - 22.0 - x),
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let block = Block::new(ui, job, TextStyle::new(12.0, 400.0, 1.5));
    block.paint(ui.painter(), pos2(x, rect.center().y - 9.0));
    ui.ctx().request_repaint();
}

/// A reaction this account gives counts as a use for the picker's "Häufig
/// verwendet" (useReaction.ts); one taken back does not.
fn note_reaction(ctx: &egui::Context, me: Uuid, emoji: &str, add: bool) {
    if add {
        emoji_usage::record(ctx, me, emoji, emoji_usage::Use::Reaction);
    }
}

/// The bar's three quick reactions for this pane: the most used reactions
/// when the conversation opened, filled up from 👍 ❤️ 😂 (GEL-177).
fn pane_quick(ctx: &egui::Context, me: Uuid, pane: &mut PaneState) -> Vec<String> {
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
fn react(
    ctx: &egui::Context,
    client: &Client,
    pane: &mut PaneState,
    me: Uuid,
    id: Uuid,
    emoji: &str,
    add: bool,
    now_t: f64,
) {
    pane.intents.insert((id, emoji.to_owned()), (add, now_t));
    client.set_reaction(id, emoji, add);
    note_reaction(ctx, me, emoji, add);
}

/// The menu of a row, the pickers and the delete confirmation.
fn overlays(ui: &mut Ui, app: &mut AppCtx, conv: &Conversation, chat: &mut ChatState, me: Uuid) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ctx = ui.ctx().clone();
    let client = app.client;
    let channel = conv.channel;
    let now_t = ui.input(|i| i.time);
    let pane = chat.panes.entry(channel).or_default();

    // Message menu: quick reactions, what was clicked, reply, edit, copy,
    // delete.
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
        let can_react = conv.can_send;
        let can_edit = mine && conv.can_send && message.gif.is_none();
        let can_delete = mine || conv.can_moderate;
        let reacted: Vec<String> = message
            .reactions
            .iter()
            .filter(|r| r.user_ids.contains(&me))
            .map(|r| r.emoji.clone())
            .collect();
        let target = pane.menu_target.clone();
        let entries = menu_entries(
            &target,
            conv.can_send,
            can_edit,
            !message.content.is_empty(),
            can_delete,
        );
        let mut chosen: Option<MenuChoice> = None;
        let open = crate::widgets::Popover::new(("message-menu", id), anchor)
            .align_end()
            .min_width(if can_react { 280.0 } else { 220.0 })
            .show(&ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                if can_react {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(280.0, 2.0 + 36.0 + 8.0), egui::Sense::hover());
                    let mut x = row.left() + 2.0;
                    for emoji in ["👍", "❤️", "😂", "😮", "😢", "🎉"] {
                        let r = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(36.0, 36.0));
                        let resp = ui.interact(
                            r,
                            egui::Id::unique(("gelabber-quick", id, emoji)),
                            egui::Sense::click(),
                        );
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
                        crate::widgets::Tooltip::new(&label)
                            .on_hover(&resp, crate::widgets::tooltip::Side::Above);
                        if resp.clicked() {
                            chosen = Some(MenuChoice::React(emoji.to_owned(), !given));
                        }
                        x += 40.0;
                    }
                    let r = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(36.0, 36.0));
                    let resp = ui.interact(
                        r,
                        egui::Id::unique(("gelabber-quick-more", id)),
                        egui::Sense::click(),
                    );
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
                for entry in entries {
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
                    let (icon, label) = entry.look();
                    if menu_row(ui, icon, label, entry == MenuEntry::Delete) {
                        chosen = Some(MenuChoice::Entry(entry));
                    }
                }
            });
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
                    let link = client.http().url(&message_path(conv, id));
                    clipboard::copy_place_link(&ctx, &link, app.toasts);
                }
                MenuChoice::Entry(MenuEntry::Reply) => {
                    let composer = chat.composers.entry(channel).or_default();
                    composer.reply = Some((id, message.author.name.clone()));
                    composer.focus = true;
                }
                MenuChoice::Entry(MenuEntry::Edit) => {
                    pane.start_edit(id, mentions::from_wire(&message.content, &conv.members));
                }
                MenuChoice::Entry(MenuEntry::CopyText) => {
                    let text = mentions::from_wire(&message.content, &conv.members);
                    clipboard::copy_message(&ctx, &text, app.toasts);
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
    let pane = chat.panes.entry(channel).or_default();

    // Delete confirmation.
    if let Some(id) = pane.confirm_delete {
        let author = client.with_state(|s| {
            s.find_message(id)
                .map(|m| (m.author.id, m.author.name.clone()))
        });
        match author {
            None => pane.confirm_delete = None,
            Some((author_id, name)) => {
                let title = if author_id == me {
                    texts::delete_title_own().to_owned()
                } else {
                    texts::delete_title_other(&name)
                };
                let mut confirm = false;
                let mut cancel = false;
                let output = Modal::new(("delete", id), &title).show(
                    &ctx,
                    |ui| {
                        crate::text::label(ui, texts::delete_message(), crate::text::BODY, c.muted);
                    },
                    Some(&mut |ui: &mut Ui| {
                        if ui.add(Button::new(common::delete()).danger()).clicked() {
                            confirm = true;
                        }
                        if ui.add(Button::new(common::cancel())).clicked() {
                            cancel = true;
                        }
                    }),
                );
                if confirm {
                    client.delete_message(id);
                }
                if confirm || cancel || output.close_requested {
                    pane.confirm_delete = None;
                }
            }
        }
    }

    // The reaction picker.
    if let Some(id) = pane.picker {
        match emoji::show(
            &ctx,
            ("reaction", id),
            texts::reactions_pick(),
            me,
            &mut chat.picker,
        ) {
            Some(emoji::PickerEvent::Picked { emoji, keep_open }) => {
                let pane = chat.panes.entry(channel).or_default();
                let add = !client
                    .with_state(|s| s.find_message(id).is_some_and(|m| m.reacted(&emoji, me)));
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
    // A picture shown large.
    let pane = chat.panes.entry(channel).or_default();
    if let Some(view) = pane.lightbox.as_mut() {
        let (close, download) = attachments::lightbox(&ctx, app.images, view);
        if let Some(shown) = view.current().filter(|_| download) {
            let (url, name) = (shown.url.clone(), shown.name.clone());
            // An attachment as a download; a preview's picture as it is.
            let fetch = if url.starts_with("/api/attachments/") {
                format!("{url}?download=1")
            } else {
                url.clone()
            };
            let name = if name.is_empty() {
                url.rsplit('/')
                    .next()
                    .unwrap_or("")
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .to_owned()
            } else {
                name.clone()
            };
            attachments::download(&ctx, client, &fetch, &name);
        }
        if close {
            pane.lightbox = None;
        }
    }
    // An alt text being written (#575): for a composer file, or one of my
    // sent pictures.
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
            alt_text::AltOutcome::Save(_) if dialog.saving => {}
            alt_text::AltOutcome::Save(text) => {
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
            alt_text::AltOutcome::Save(text) => {
                if let alt_text::AltTarget::Composer(i) = dialog.target
                    && let Some(file) = composer.files.get_mut(i)
                {
                    file.description = alt_text::normalised(&text);
                }
                composer.alt = None;
            }
        }
    }
    // The composer's GIF picker.
    let open = chat.composers.get(&channel).is_some_and(|c| c.gif_open);
    if open {
        match gif::show(&ctx, client, app.images, &mut chat.gif) {
            Some(Some(pick)) => {
                let composer = chat.composers.entry(channel).or_default();
                composer.gif_open = false;
                let reply = composer.reply.take().map(|(id, _)| id);
                composer.focus = true;
                client.send_gif(channel, pick, reply);
                chat.panes.entry(channel).or_default().to_latest = true;
                chat.gif = Default::default();
            }
            Some(None) => {
                chat.composers.entry(channel).or_default().gif_open = false;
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

enum MenuChoice {
    React(String, bool),
    Picker,
    Entry(MenuEntry),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuEntry {
    CopySelection,
    CopyLink,
    OpenLink,
    Reply,
    Edit,
    CopyText,
    /// The message's own address (GEL-310).
    CopyMessageLink,
    Delete,
}

impl MenuEntry {
    /// Whether it is about what was clicked, not the whole message.
    fn of_target(self) -> bool {
        matches!(self, Self::CopySelection | Self::CopyLink | Self::OpenLink)
    }

    fn look(self) -> (crate::icons::Icon, &'static str) {
        use crate::icons::Icon;
        match self {
            Self::CopySelection => (Icon::Copy, common::copy()),
            Self::CopyLink => (Icon::Copy, texts::menu_copy_link()),
            Self::OpenLink => (Icon::Link, texts::menu_open_link()),
            Self::Reply => (Icon::Reply, texts::row_reply()),
            Self::Edit => (Icon::Pencil, texts::row_edit()),
            Self::CopyText => (Icon::Copy, texts::menu_copy_text()),
            Self::CopyMessageLink => (Icon::Link, texts::place_link_copy()),
            Self::Delete => (Icon::Trash, common::delete()),
        }
    }
}

/// The menu's rows below the quick reactions, in order.
fn menu_entries(
    target: &row::MenuTarget,
    can_reply: bool,
    can_edit: bool,
    has_text: bool,
    can_delete: bool,
) -> Vec<MenuEntry> {
    [
        (target.selection.is_some(), MenuEntry::CopySelection),
        (target.link.is_some(), MenuEntry::CopyLink),
        (target.link.is_some(), MenuEntry::OpenLink),
        (can_reply, MenuEntry::Reply),
        (can_edit, MenuEntry::Edit),
        (has_text, MenuEntry::CopyText),
        (true, MenuEntry::CopyMessageLink),
        (can_delete, MenuEntry::Delete),
    ]
    .into_iter()
    .filter_map(|(shown, entry)| shown.then_some(entry))
    .collect()
}

/// `.lr-message-menu-item`: gap 10, min-height 32, padding 0 10, icon 18.
fn menu_row(ui: &mut Ui, icon: crate::icons::Icon, label: &str, danger: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width().max(220.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, crate::theme::corner(5.0), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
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

#[cfg(test)]
mod tests_jumps;
#[cfg(test)]
mod tests_links;

#[cfg(test)]
mod tests {
    use super::*;

    fn enter(modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// A reaction this account gives counts as a use of that emoji for the
    /// picker's "Häufig verwendet"; one taken back does not (GEL-181).
    #[test]
    fn a_reaction_given_counts_and_one_taken_back_does_not() {
        use super::emoji_usage::{Use, ranked};
        let _config = crate::platform::paths::testing::TempConfig::new("note-reaction");
        let ctx = egui::Context::default();
        let me = Uuid::from_u128(1);
        super::note_reaction(&ctx, me, "👍", true);
        super::note_reaction(&ctx, me, "🎉", false);
        assert_eq!(ranked(&ctx, me, Some(Use::Reaction), 3), ["👍"]);
        assert!(ranked(&ctx, me, Some(Use::Insert), 3).is_empty());
    }

    /// The bar's three quick reactions are taken when the conversation
    /// opens: a click raises its own count, and a bar that reordered under
    /// the pointer would send the next click to another emoji (GEL-177).
    #[test]
    fn the_three_are_taken_once_per_opened_conversation() {
        use super::emoji_usage::{Use, record};
        let _config = crate::platform::paths::testing::TempConfig::new("quick-reactions");
        let ctx = egui::Context::default();
        let me = Uuid::from_u128(1);
        let mut open = PaneState::default();
        assert_eq!(pane_quick(&ctx, me, &mut open), ["👍", "❤️", "😂"]);
        for _ in 0..3 {
            record(&ctx, me, "🎉", Use::Reaction);
        }
        assert_eq!(pane_quick(&ctx, me, &mut open), ["👍", "❤️", "😂"]);
        // Opened again: a new pane.
        let mut reopened = PaneState::default();
        assert_eq!(pane_quick(&ctx, me, &mut reopened), ["🎉", "👍", "❤️"]);
        // The counts are written by a thread; it is done before the
        // directory goes.
        assert!(crate::platform::paths::flush(
            std::time::Duration::from_secs(5)
        ));
    }

    #[test]
    fn the_gif_status_is_asked_per_account_and_again_after_a_failure() {
        let t0 = std::time::Instant::now();
        let mut asked = None;
        assert!(ask_gifs(&mut asked, 1, true, false, t0));
        // Asked: not again while it runs or once it is in.
        assert!(!ask_gifs(&mut asked, 1, true, false, t0));
        assert!(!ask_gifs(&mut asked, 1, false, false, t0));
        // Signed out and in: the status was dropped, it is asked again.
        assert!(ask_gifs(&mut asked, 2, true, false, t0));
        // A failed ask waits, then goes again.
        assert!(!ask_gifs(&mut asked, 2, false, true, t0));
        assert!(!ask_gifs(&mut asked, 2, false, true, t0 + GIFS_RETRY / 2));
        assert!(ask_gifs(&mut asked, 2, false, true, t0 + GIFS_RETRY));
        assert!(!ask_gifs(&mut asked, 2, false, true, t0 + GIFS_RETRY));
    }

    #[test]
    fn another_account_gets_none_of_the_chat_state() {
        let ctx = egui::Context::default();
        let (a, b, channel) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        switch_account(&ctx, a);
        restore_drafts(&ctx, HashMap::from([(channel, "Geheim".to_owned())]));
        chat_state(&ctx)
            .lock()
            .searches
            .entry(channel)
            .or_default()
            .text = "Urlaub".into();
        // The same account again keeps it.
        switch_account(&ctx, a);
        assert_eq!(
            drafts(&ctx).get(&channel).map(String::as_str),
            Some("Geheim")
        );
        switch_account(&ctx, b);
        assert!(drafts(&ctx).is_empty());
        assert!(with_drafts(&ctx).is_empty());
        assert!(chat_state(&ctx).lock().searches.is_empty());
    }

    #[test]
    fn shift_enter_is_not_a_plain_enter() {
        let mut input = egui::InputState::default();
        input.events = vec![enter(egui::Modifiers::SHIFT)];
        assert!(!consume_plain(&mut input, egui::Key::Enter));
        // It stays for the text field, which breaks the line.
        assert_eq!(input.events.len(), 1);
        input.events = vec![enter(egui::Modifiers::NONE)];
        assert!(consume_plain(&mut input, egui::Key::Enter));
        assert!(input.events.is_empty());
    }
}

#[cfg(test)]
mod page_tests {
    use crate::app::testkit::{click, click_role};
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label, workspace};
    use crate::platform::paths::testing::TempConfig;

    const DM: &str = "00000000-0000-4000-8000-0000000000d1";

    /// Jonas's message `n` in #allgemein, a minute after the one before.
    fn history_message(n: u8, content: &str) -> serde_json::Value {
        json!({
            "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
            "channel_id": crate::app::testkit::ALLGEMEIN,
            "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
            "content": content,
            "created_at": format!("2026-11-05T16:{n:02}:00Z"),
            "edited_at": null,
            "revision": 0,
            "created_order": n,
        })
    }

    fn dms(method: &str, path: &str) -> Option<Reply> {
        let dm = json!({
            "id": DM, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null}
        });
        match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([dm]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::error(503, "internal")),
            ("GET", p) if p.starts_with("/channels/") && p.ends_with("/messages") => {
                Some(Reply::json(json!({"messages": [], "has_more": false})))
            }
            _ => workspace(method, path),
        }
    }

    /// A message event on #allgemein as the gateway sends it: `n` on the
    /// stand-in gateway's epoch, the message as `d`.
    fn created_event(n: u64, message: &serde_json::Value) -> serde_json::Value {
        use crate::app::testkit::{ALLGEMEIN, EPOCH, HOME};
        json!({"op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": n, "ep": EPOCH,
               "i": message["id"], "d": message, "r": message["revision"]})
    }

    /// The messages of #allgemein the stand-in holds: what the test sent or
    /// pushed, as the API would have them.
    type Kept = std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>;

    /// The stand-in API with its gateway: Wohnzimmer, Lena may write, and
    /// #allgemein's history is `kept`. A sent message joins `kept`.
    fn live_api(kept: &Kept) -> FakeApi {
        use crate::app::testkit::{ALLGEMEIN, LENA};
        let kept = kept.clone();
        FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let messages = kept.lock().clone();
                Some(Reply::json(
                    json!({"messages": messages, "has_more": false}),
                ))
            }
            ("POST", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let body: serde_json::Value = serde_json::from_str(body).ok()?;
                let message = json!({
                    "id": "00000000-0000-4000-8000-000000000201",
                    "channel_id": ALLGEMEIN,
                    "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                    "content": body["content"],
                    "created_at": "2026-11-27T12:00:00Z",
                    "edited_at": null,
                    "revision": 1,
                    "created_order": 1,
                    "nonce": body["nonce"],
                });
                kept.lock().push(message.clone());
                Some(Reply::json(message))
            }
            _ => {
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply
                    .body
                    .get_mut("permissions")
                    .and_then(|p| p.as_array_mut())
                {
                    list.push(json!("send_messages"));
                }
                Some(reply)
            }
        })
    }

    /// #allgemein open, its topic subscribed, and the round of recovery the
    /// gateway's opening starts behind it: its requests are seen after
    /// `GET /ws`, and idle waits for the rest of it.
    fn open_live(api: &FakeApi) -> egui_kittest::Harness<'static, crate::setup::Launcher> {
        use crate::app::testkit::{ALLGEMEIN, HOME, wait_until_idle};
        let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(
            &mut harness,
            "the subscription and the recovery round",
            |_| {
                let seen = api.seen.lock();
                let after = seen
                    .iter()
                    .position(|r| r == "GET /ws")
                    .map_or(&seen[..0], |at| &seen[at..]);
                api.gateway.subscribed(HOME, Some(ALLGEMEIN))
                    && ["GET /servers", "GET /dms", "GET /messages/unread"]
                        .iter()
                        .all(|r| after.iter().any(|s| s == r))
            },
        );
        wait_until_idle(&mut harness);
        harness
    }

    /// Text typed into the composer and sent with Enter goes to the API and
    /// shows once, also when the gateway brings it back to its author, as
    /// the real one does (GEL-376).
    #[test]
    fn a_message_sent_through_the_app_shows_once() {
        use crate::app::testkit::{ALLGEMEIN, wait_until_idle};
        use egui::accesskit::Role;
        let _config = TempConfig::new("send-message");
        let kept = Kept::default();
        let api = live_api(&kept);
        let mut harness = open_live(&api);
        click(&mut harness, "Nachricht an #allgemein");
        harness.event(egui::Event::Text("Hallo aus der App".into()));
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the message at the API", |_| {
            !kept.lock().is_empty()
        });
        let message = kept.lock()[0].clone();
        assert_eq!(message["content"], "Hallo aus der App");
        assert!(message["nonce"].is_string(), "{message}");
        api.gateway.push(created_event(1, &message));
        // Frames come in order: once the next one is drawn, the echo was read.
        let later = history_message(2, "Und noch eine");
        kept.lock().push(later.clone());
        api.gateway.push(created_event(2, &later));
        wait_for_label(&mut harness, "Und noch eine");
        wait_until_idle(&mut harness);
        assert!(
            harness
                .query_by_role_and_label(Role::Label, "Hallo aus der App")
                .is_some()
        );
        // Drawn rows with one id share one node, so the count is the store's.
        let id: uuid::Uuid = message["id"].as_str().expect("id").parse().expect("uuid");
        let channel: uuid::Uuid = ALLGEMEIN.parse().expect("uuid");
        let rows = harness
            .state_mut()
            .app()
            .expect("app")
            .client()
            .with_state(|s| {
                s.messages(channel)
                    .map_or(0, |h| h.messages.iter().filter(|m| m.id == id).count())
            });
        assert_eq!(rows, 1, "the sent message, once");
    }

    /// Another person's message arrives over the gateway while the channel
    /// is open and is drawn (GEL-376).
    #[test]
    fn a_message_from_another_person_arrives_live() {
        let _config = TempConfig::new("receive-message");
        let kept = Kept::default();
        let api = live_api(&kept);
        let mut harness = open_live(&api);
        let message = history_message(1, "Seid ihr heute Abend da?");
        kept.lock().push(message.clone());
        api.gateway.push(created_event(1, &message));
        wait_for_label(&mut harness, "Seid ihr heute Abend da?");
    }

    /// `DmChannelPage`: the conversation's own fetch failed, so the page
    /// says so even though the list knows the DM.
    #[test]
    fn a_listed_dm_shows_its_load_error() {
        let _config = TempConfig::new("dm-load-error");
        let api = FakeApi::start(true, |method, path, _| dms(method, path));
        let mut harness = launcher(&api, &format!("/d/{DM}"));
        wait_for_label(
            &mut harness,
            "Diese Unterhaltung konnte nicht geladen werden.",
        );
        assert!(api.saw(&format!("GET /dms/{DM}")));
        // The list still has Jonas.
        harness.get_by_label("Jonas");
    }

    /// The conversation is gone (its peer deleted their account): the page
    /// says so in a toast and opens the list, which no longer has it
    /// (`DmChannelPage`, #519). Opened again, the page goes by the server's
    /// new answer, not by the one that closed it.
    #[test]
    fn a_gone_dm_says_why_and_opens_the_list() {
        use crate::app::testkit::{wait_for_path, wait_until_idle};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let _config = TempConfig::new("dm-gone");
        let here = Arc::new(AtomicBool::new(false));
        let found = here.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/dms/{DM}") && found.load(Ordering::SeqCst) => {
                Some(Reply::json(json!({
                    "id": DM, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                    "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null}
                })))
            }
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::error(404, "not_found")),
            _ => dms(method, path),
        });
        let mut harness = launcher(&api, &format!("/d/{DM}"));
        wait_for_path(&mut harness, "/d");
        wait_for_label(
            &mut harness,
            "Diese Unterhaltung gibt es nicht mehr, etwa weil das andere Konto gelöscht wurde.",
        );
        wait_until_idle(&mut harness);
        // Forgotten, so an opening in the same frame cannot act on it.
        let key = format!("dm_load:{DM}");
        let kept = harness
            .state_mut()
            .app()
            .expect("app")
            .client()
            .with_state(|s| s.op(&key).is_some());
        assert!(!kept, "the answer that closed the page is forgotten");
        here.store(true, Ordering::SeqCst);
        harness
            .state_mut()
            .app()
            .expect("app")
            .navigate(&format!("/d/{DM}"));
        crate::app::testkit::wait_for_text(&mut harness, "Nachricht an");
        wait_until_idle(&mut harness);
        assert_eq!(
            harness.state_mut().app().expect("app").nav().route().path(),
            format!("/d/{DM}"),
        );
    }

    /// The user's own message request: each message the server took counts
    /// down the note at once, before the DM's fetch confirms it, and the
    /// last allowed one turns it into "Warte" (#563, GEL-97).
    #[test]
    fn a_sent_request_message_counts_down_at_once() {
        use std::sync::atomic::{AtomicI64, Ordering};
        use std::sync::{Arc, Condvar, Mutex};
        let _config = TempConfig::new("dm-request-count");
        let sent = Arc::new(AtomicI64::new(0));
        // The DM's fetches after a send wait until the end of the test.
        let hold = Arc::new((Mutex::new(true), Condvar::new()));
        let (count, held) = (sent.clone(), hold.clone());
        let dm = move |remaining: i64| {
            json!({
                "id": DM, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
                "request": {"incoming": false, "remaining": remaining}
            })
        };
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([dm(2)]))),
            ("GET", p) if p == format!("/dms/{DM}") => {
                if count.load(Ordering::SeqCst) > 0 {
                    let (lock, ready) = &*held;
                    let mut waiting = lock.lock().expect("hold");
                    while *waiting {
                        waiting = ready.wait(waiting).expect("hold");
                    }
                }
                Some(Reply::json(dm(2 - count.load(Ordering::SeqCst))))
            }
            ("POST", p) if p == format!("/channels/{DM}/messages") => {
                let body: serde_json::Value = serde_json::from_str(body).ok()?;
                let n = count.fetch_add(1, Ordering::SeqCst) + 1;
                Some(Reply::json(json!({
                    "id": format!("00000000-0000-4000-8000-0000000002{n:02}"),
                    "channel_id": DM,
                    "author": {"id": crate::app::testkit::LENA, "name": "Lena", "avatar_url": null},
                    "content": body["content"],
                    "created_at": format!("2026-11-27T12:0{n}:00Z"),
                    "edited_at": null,
                    "revision": 1,
                    "created_order": n,
                    "nonce": body["nonce"],
                })))
            }
            _ => dms(method, path),
        });
        let mut harness = launcher(&api, &format!("/d/{DM}"));
        wait_for_label(
            &mut harness,
            "Nachrichtenanfrage: Bis Jonas annimmt, gehen noch 2 Nachrichten, nur Text ohne Links.",
        );
        crate::app::testkit::click_node(&mut harness, "the composer", |h| {
            h.query_by_label_contains("Nachricht an")
                .map(crate::app::testkit::id_of)
        });
        harness.event(egui::Event::Text("Hallo Jonas".into()));
        harness.key_press(egui::Key::Enter);
        wait_for_label(
            &mut harness,
            "Nachrichtenanfrage: Bis Jonas annimmt, geht noch 1 Nachricht, nur Text ohne Links.",
        );
        harness.event(egui::Event::Text("Noch eine".into()));
        harness.key_press(egui::Key::Enter);
        let full =
            "Nachrichtenanfrage: Warte, bis Jonas annimmt. Mehr Nachrichten gehen erst danach.";
        wait_for_label(&mut harness, full);
        assert_eq!(sent.load(Ordering::SeqCst), 2);
        // The fetches only confirm it.
        *hold.0.lock().expect("hold") = false;
        hold.1.notify_all();
        crate::app::testkit::wait_until_idle(&mut harness);
        harness.get_by_label(full);
    }

    /// A send into the user's message request whose answer was lost may
    /// still have counted: the DM is fetched again and its note says what
    /// the server counted (#563, GEL-97).
    #[test]
    fn a_lost_request_send_asks_the_server_what_counted() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicI64, Ordering};
        let _config = TempConfig::new("dm-request-lost");
        let saved = Arc::new(AtomicI64::new(0));
        let count = saved.clone();
        let dm = move |remaining: i64| {
            json!({
                "id": DM, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
                "request": {"incoming": false, "remaining": remaining}
            })
        };
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([dm(2)]))),
            ("GET", p) if p == format!("/dms/{DM}") => {
                Some(Reply::json(dm(2 - count.load(Ordering::SeqCst))))
            }
            // Saved, but the answer is a gateway's error.
            ("POST", p) if p == format!("/channels/{DM}/messages") => {
                count.fetch_add(1, Ordering::SeqCst);
                Some(Reply::error(502, "internal"))
            }
            _ => dms(method, path),
        });
        let mut harness = launcher(&api, &format!("/d/{DM}"));
        wait_for_label(
            &mut harness,
            "Nachrichtenanfrage: Bis Jonas annimmt, gehen noch 2 Nachrichten, nur Text ohne Links.",
        );
        crate::app::testkit::click_node(&mut harness, "the composer", |h| {
            h.query_by_label_contains("Nachricht an")
                .map(crate::app::testkit::id_of)
        });
        harness.event(egui::Event::Text("Hallo Jonas".into()));
        harness.key_press(egui::Key::Enter);
        wait_for_label(
            &mut harness,
            "Nachrichtenanfrage: Bis Jonas annimmt, geht noch 1 Nachricht, nur Text ohne Links.",
        );
        assert_eq!(saved.load(Ordering::SeqCst), 1);
    }

    /// The list did not load: the page fetches its DM anyway and shows the
    /// conversation (`useDm` does not wait for the list).
    #[test]
    fn a_dm_opens_when_the_list_failed() {
        let _config = TempConfig::new("dm-list-failed");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::error(503, "internal")),
            ("GET", p) if p == format!("/dms/{DM}") => {
                let reply = dms("GET", "/dms")?;
                Some(Reply::json(reply.body[0].clone()))
            }
            _ => dms(method, path),
        });
        let mut harness = launcher(&api, &format!("/d/{DM}"));
        wait_for(&mut harness, "the conversation", |h| {
            h.query_by_label_contains("Nachricht an").is_some()
        });
        assert!(api.saw(&format!("GET /dms/{DM}")));
        assert!(
            harness
                .query_by_label("Diese Unterhaltung konnte nicht geladen werden.")
                .is_none()
        );
    }

    /// Message text selects like the browser's: a drag from one message
    /// into the next and Ctrl+C copy both; names and times stay out, and a
    /// right click on the text still opens the row's menu.
    #[test]
    fn message_text_selects_across_rows() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("text-select");
        let message = |n: u8, author: (&str, &str), content: &str| {
            json!({
                "id": format!("00000000-0000-4000-8000-0000000000e{n}"),
                "channel_id": ALLGEMEIN,
                "author": {"id": author.0, "name": author.1, "avatar_url": null},
                "content": content,
                "created_at": format!("2026-11-05T16:2{n}:00Z"),
                "edited_at": null,
                "revision": 0,
                "created_order": n,
            })
        };
        let jonas = ("00000000-0000-4000-8000-00000000007c", "Jonas");
        let mira = ("00000000-0000-4000-8000-00000000007d", "Mira");
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                Some(Reply::json(json!({
                    "messages": [
                        message(1, jonas, "Film oder Spiel heute?"),
                        message(2, mira, "Erst Film, dann **Spiel**.")
                    ],
                    "has_more": false
                })))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Film oder Spiel heute?");
        harness.run_steps(4);
        let first = harness.get_by_label("Film oder Spiel heute?").rect();
        let second = harness.get_by_label("Erst Film, dann Spiel.").rect();
        assert!(first.bottom() < second.top());

        harness.hover_at(first.left_center() + egui::vec2(1.0, 0.0));
        harness.drag_at(first.left_center() + egui::vec2(1.0, 0.0));
        harness.hover_at(first.center());
        harness.hover_at(second.center());
        harness.hover_at(second.right_center());
        harness.event(egui::Event::PointerButton {
            pos: second.right_center(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        let settled: Vec<String> = harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::TextSelectionSettled(text) => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            settled,
            vec!["Film oder Spiel heute?\n\nErst Film, dann Spiel.".to_owned()]
        );
        harness.event(egui::Event::Copy);
        harness.step();
        let copied: Vec<String> = harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            copied,
            vec!["Film oder Spiel heute?\n\nErst Film, dann Spiel.".to_owned()]
        );

        harness
            .get_by_label("Erst Film, dann Spiel.")
            .click_secondary();
        wait_for_label(&mut harness, "Text kopieren");
    }

    /// A message that arrives while the window is in the background is
    /// marked read once the window has the focus again.
    #[test]
    fn the_newest_message_is_marked_read_when_the_window_gets_the_focus() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("read-on-focus");
        // The history arrives once the window is in the background.
        let go = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let gate = go.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                while !gate.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Some(Reply::json(json!({
                    "messages": [{
                        "id": "00000000-0000-4000-8000-0000000000e1",
                        "channel_id": ALLGEMEIN,
                        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
                        "content": "Kommt ihr heute?",
                        "created_at": "2026-11-05T16:21:00Z",
                        "edited_at": null,
                        "revision": 0,
                        "created_order": 1,
                    }],
                    "has_more": false
                })))
            }
            ("PUT", p) if p == format!("/channels/{ALLGEMEIN}/read") => Some(Reply::json(json!({
                "channel_id": ALLGEMEIN, "last_read_message_id": null, "mention_count": 0
            }))),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        harness.input_mut().focused = false;
        harness.step();
        go.store(true, std::sync::atomic::Ordering::Release);
        wait_for_label(&mut harness, "Kommt ihr heute?");
        // Opening marks nothing in the client core; the pane marks nothing
        // while the window is in the background.
        let read = format!("PUT /channels/{ALLGEMEIN}/read");
        let marks = || api.seen.lock().iter().filter(|r| **r == read).count();
        crate::app::testkit::wait_until_idle(&mut harness);
        let before = marks();
        assert_eq!(before, 0);
        harness.input_mut().focused = true;
        wait_for(&mut harness, "the read mark", |_| marks() > before);
    }

    /// An edit the server turns down opens the editor again with what was
    /// typed; one that may not be sent says why and does not go out.
    #[test]
    fn a_refused_edit_keeps_what_was_typed() {
        use crate::app::testkit::{ALLGEMEIN, HOME, LENA};
        let _config = TempConfig::new("edit-refused");
        let id = "00000000-0000-4000-8000-0000000000e1";
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                Some(Reply::json(json!({
                    "messages": [{
                        "id": id,
                        "channel_id": ALLGEMEIN,
                        "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                        "content": "Kommt ihr heute?",
                        "created_at": "2026-11-05T16:21:00Z",
                        "edited_at": null,
                        "revision": 0,
                        "created_order": 1,
                    }],
                    "has_more": false
                })))
            }
            ("PATCH", p) if p == format!("/messages/{id}") => Some(Reply::error(503, "internal")),
            _ => {
                // Lena may write.
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply
                    .body
                    .get_mut("permissions")
                    .and_then(|p| p.as_array_mut())
                {
                    list.push(json!("send_messages"));
                }
                Some(reply)
            }
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Kommt ihr heute?");
        harness.run_steps(4);
        // ↑ in the empty composer edits my last message.
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        click(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowUp);
        wait_for_label(&mut harness, "Speichern");
        harness.run_steps(2);
        let editing = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            let chat = super::chat_state(&h.ctx);
            let chat = chat.lock();
            chat.panes
                .values()
                .find_map(|p| p.editing.as_ref().map(|(_, d)| d.clone()))
        };
        assert_eq!(editing(&harness).as_deref(), Some("Kommt ihr heute?"));
        // Too long to send: the editor says so and Enter does nothing.
        harness.event(egui::Event::Text("x".repeat(2000)));
        harness.run_steps(2);
        wait_for_label(&mut harness, "Nachricht: zu lang.");
        harness.key_press(egui::Key::Enter);
        harness.run_steps(4);
        assert!(!api.saw(&format!("PATCH /messages/{id}")));
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.event(egui::Event::Text("Kommt ihr heute? Ja!".into()));
        harness.run_steps(2);
        assert!(harness.query_by_label("Nachricht: zu lang.").is_none());
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the refused edit", |h| {
            api.saw(&format!("PATCH /messages/{id}")) && editing(h).is_some()
        });
        assert_eq!(editing(&harness).as_deref(), Some("Kommt ihr heute? Ja!"));
    }

    /// The editor's emoji button opens the picker; its Esc closes only the
    /// picker, not the edit, and does not mark the conversation read.
    #[test]
    fn the_editors_emoji_button_opens_the_picker() {
        use crate::app::testkit::{ALLGEMEIN, HOME, LENA};
        let _config = TempConfig::new("edit-emoji");
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
                let mut mine = history_message(1, "Kommt ihr heute?");
                mine["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
                return Some(Reply::json(json!({"messages": [mine], "has_more": false})));
            }
            if method == "PUT" && path == format!("/channels/{ALLGEMEIN}/read") {
                return Some(Reply::json(json!({
                    "channel_id": ALLGEMEIN, "server_id": HOME, "read_message_id": null,
                    "read_at": null, "read_order": null,
                    "membership_at": "2026-11-01T00:00:00Z", "latest_order": null,
                    "unread_count": 0, "mention_count": 0,
                })));
            }
            // Lena may write.
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Kommt ihr heute?");
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        click(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowUp);
        wait_for_label(&mut harness, "Speichern");
        crate::app::testkit::wait_until_idle(&mut harness);
        let named = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_label("Emoji einfügen").count()
        };
        // The composer's and, above it, the editor's.
        assert_eq!(named(&harness), 2);
        harness
            .query_all_by_label("Emoji einfügen")
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .expect("the editor's button")
            .click();
        // With the dialog's title.
        wait_for(&mut harness, "the picker", |h| named(h) == 3);
        harness.run_steps(3);
        let read = format!("PUT /channels/{ALLGEMEIN}/read");
        let reads = || api.seen.lock().iter().filter(|s| **s == read).count();
        let before = reads();
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the picker to close", |h| named(h) == 2);
        crate::app::testkit::wait_until_idle(&mut harness);
        harness.get_by_label("Speichern");
        assert_eq!(reads(), before);
    }

    #[test]
    fn menu_entries_follow_what_was_clicked() {
        use super::{MenuEntry::*, menu_entries, row};
        let on = |link: Option<&str>, selection: Option<&str>| row::MenuTarget {
            link: link.map(str::to_owned),
            selection: selection.map(str::to_owned),
        };
        assert_eq!(
            menu_entries(
                &on(Some("https://example.org"), Some("Plan")),
                true,
                true,
                true,
                true
            ),
            [
                CopySelection,
                CopyLink,
                OpenLink,
                Reply,
                Edit,
                CopyText,
                CopyMessageLink,
                Delete
            ]
        );
        assert_eq!(
            menu_entries(&on(None, None), true, false, true, false),
            [Reply, CopyText, CopyMessageLink]
        );
        assert_eq!(
            menu_entries(&on(None, Some("Plan")), false, false, true, false),
            [CopySelection, CopyText, CopyMessageLink]
        );
    }

    /// Keeps what was copied for [`copied`] instead of the system clipboard.
    fn record_copies(ctx: &egui::Context) {
        super::clipboard::set_copier(ctx, |ctx, text| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), text.to_owned()));
            true
        });
    }

    fn copied(ctx: &egui::Context) -> Option<String> {
        ctx.data(|d| d.get_temp(egui::Id::unique("copied")))
    }

    #[test]
    fn a_right_click_on_a_link_offers_its_address() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("link-menu");
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                Some(Reply::json(json!({
                    "messages": [history_message(1, "Plan: https://example.org/plan")],
                    "has_more": false
                })))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "https://example.org/plan");
        harness.run_steps(4);
        record_copies(&harness.ctx);
        harness
            .get_by_role_and_label(egui::accesskit::Role::Link, "https://example.org/plan")
            .click_secondary();
        wait_for_label(&mut harness, "Linkadresse kopieren");
        assert!(harness.query_by_label("Kopieren").is_none());
        let top = |label: &str| harness.get_by_label(label).rect().top();
        assert!(top("Linkadresse kopieren") < top("Link öffnen"));
        assert!(top("Link öffnen") < top("Text kopieren"));
        click(&mut harness, "Linkadresse kopieren");
        wait_for_label(&mut harness, "Text kopiert.");
        assert_eq!(
            copied(&harness.ctx).as_deref(),
            Some("https://example.org/plan")
        );
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Linkadresse kopieren").is_none()
        });
    }

    /// The right click's press ends the selection; the menu still copies it.
    #[test]
    fn a_right_click_on_selected_text_offers_copy() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("selection-menu");
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let mut second = history_message(2, "Erst Film, dann **Spiel**.");
                second["author"] = json!({
                    "id": "00000000-0000-4000-8000-00000000007d", "name": "Mira", "avatar_url": null
                });
                Some(Reply::json(json!({
                    "messages": [history_message(1, "Film oder Spiel heute?"), second],
                    "has_more": false
                })))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Film oder Spiel heute?");
        harness.run_steps(4);
        record_copies(&harness.ctx);
        let first = harness.get_by_label("Film oder Spiel heute?").rect();
        let second = harness.get_by_label("Erst Film, dann Spiel.").rect();
        harness.hover_at(first.left_center() + egui::vec2(1.0, 0.0));
        harness.drag_at(first.left_center() + egui::vec2(1.0, 0.0));
        harness.hover_at(first.center());
        harness.hover_at(second.center());
        harness.hover_at(second.right_center());
        harness.event(egui::Event::PointerButton {
            pos: second.right_center(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();

        harness
            .get_by_label("Erst Film, dann Spiel.")
            .click_secondary();
        wait_for_label(&mut harness, "Kopieren");
        let top = |label: &str| harness.get_by_label(label).rect().top();
        assert!(top("Kopieren") < top("Text kopieren"));
        click(&mut harness, "Kopieren");
        wait_for_label(&mut harness, "Text kopiert.");
        assert_eq!(
            copied(&harness.ctx).as_deref(),
            Some("Film oder Spiel heute?\n\nErst Film, dann Spiel.")
        );

        // A plain click selects nothing.
        click(&mut harness, "Film oder Spiel heute?");
        harness.run_steps(2);
        harness
            .get_by_label("Film oder Spiel heute?")
            .click_secondary();
        wait_for_label(&mut harness, "Text kopieren");
        assert!(harness.query_by_label("Kopieren").is_none());
    }

    /// Two members share a name: the edit mentions the one picked from the
    /// `@…` list, also when the server refused it once.
    #[test]
    fn an_edit_mentions_the_member_that_was_picked() {
        use crate::app::testkit::{ALLGEMEIN, HOME, LENA};
        let _config = TempConfig::new("edit-mention");
        let id = "00000000-0000-4000-8000-0000000000e1";
        let toms = ["71", "72"].map(|n| format!("00000000-0000-4000-8000-0000000000{n}"));
        let members = toms.clone();
        let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
        let bodies = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "PATCH" && path == format!("/messages/{id}") {
                bodies.lock().push(body.to_owned());
                return Some(Reply::error(503, "internal"));
            }
            if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
                let mut mine = history_message(1, "Hallo");
                mine["id"] = json!(id);
                mine["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
                return Some(Reply::json(json!({"messages": [mine], "has_more": false})));
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            if let Some(list) = reply.body.get_mut("members").and_then(|m| m.as_array_mut()) {
                for tom in &members {
                    let mut member = list[0].clone();
                    member["user_id"] = json!(tom);
                    member["name"] = json!("Tom");
                    member["role"] = json!("member");
                    list.push(member);
                }
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Hallo");
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        click(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowUp);
        wait_for_label(&mut harness, "Speichern");
        harness.run_steps(3);
        harness.event(egui::Event::Text(" @to".into()));
        harness.run_steps(3);
        harness.key_press(egui::Key::ArrowDown);
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        harness.run_steps(3);
        let editing = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            let chat = super::chat_state(&h.ctx);
            let chat = chat.lock();
            chat.panes.values().any(|p| p.editing.is_some())
        };
        for tries in 1..=2 {
            assert_eq!(sent.lock().len(), tries - 1);
            click(&mut harness, "Speichern");
            // Refused, the editor opens again.
            wait_for(&mut harness, "the refused edit", |h| {
                sent.lock().len() == tries && editing(h)
            });
            harness.run_steps(3);
        }
        for body in sent.lock().iter() {
            assert!(body.contains(&format!("Hallo <@{}>", toms[1])), "{body}");
        }
    }

    /// A first page shorter than the list: older history loads at once.
    #[test]
    fn older_history_fills_a_short_list() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("older-short");
        let pages = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let asked = pages.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let n = asked.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                let (content, more) = if n == 0 {
                    ("Neueste", true)
                } else {
                    ("Ältere", false)
                };
                Some(Reply::json(json!({
                    "messages": [history_message(10 - n as u8, content)],
                    "has_more": more
                })))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Neueste");
        // Nothing to scroll: the older page comes by itself.
        wait_for_label(&mut harness, "Ältere");
    }

    /// The read position is two pages back: 120 messages, read up to the
    /// 30th. `page` answers the second request for messages and later ones
    /// (0 = the newest page, which always comes).
    fn long_history(
        page: impl Fn(usize, fn(std::ops::RangeInclusive<i64>) -> Reply) -> Reply
        + Send
        + Sync
        + 'static,
    ) -> FakeApi {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        fn id(n: i64) -> String {
            format!("00000000-0000-4000-8000-{n:012}")
        }
        fn time(n: i64) -> String {
            format!("2026-11-05T{:02}:{:02}:00Z", 14 + n / 60, n % 60)
        }
        fn rows(range: std::ops::RangeInclusive<i64>) -> Reply {
            let has_more = *range.start() > 1;
            let page: Vec<_> = range
                .map(|n| {
                    let mut message = history_message(0, &format!("Nachricht {n}"));
                    message["id"] = json!(id(n));
                    message["created_at"] = json!(time(n));
                    message["created_order"] = json!(n);
                    message
                })
                .collect();
            Reply::json(json!({"messages": page, "has_more": has_more}))
        }
        let pages = std::sync::atomic::AtomicUsize::new(0);
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                match pages.fetch_add(1, std::sync::atomic::Ordering::AcqRel) {
                    0 => Some(rows(71..=120)),
                    n => Some(page(n, rows)),
                }
            }
            ("GET", "/messages/unread") => Some(Reply::json(json!([{
                "channel_id": ALLGEMEIN, "server_id": HOME,
                "read_message_id": id(30), "read_at": time(30), "read_order": 30,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 120,
                "unread_count": 90, "mention_count": 0,
            }]))),
            _ => workspace(method, path),
        })
    }

    /// How often the API was asked for messages.
    fn message_pages(api: &FakeApi) -> usize {
        let get = format!("GET /channels/{}/messages", crate::app::testkit::ALLGEMEIN);
        api.seen.lock().iter().filter(|s| **s == get).count()
    }

    #[test]
    fn the_new_divider_waits_for_the_read_position() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("unread-seek");
        let api = long_history(|n, rows| if n == 1 { rows(21..=70) } else { rows(1..=20) });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Neue Nachrichten");
        harness.run_steps(4);
        let rect = |label: &str| harness.get_by_label(label).rect();
        let divider = rect("Neue Nachrichten");
        assert!(divider.top() >= rect("Nachricht 30").bottom());
        assert!(divider.bottom() <= rect("Nachricht 31").top());
        harness.get_by_label("Springen");
        assert!(harness.query_by_label("Nachricht 120").is_none());
        let read = format!("PUT /channels/{ALLGEMEIN}/read");
        assert!(!api.seen.lock().contains(&read));
        assert!(message_pages(&api) >= 2);
    }

    #[test]
    fn the_search_for_the_read_position_ends_with_a_failed_page() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("unread-seek-failed");
        let api = long_history(|_, _| Reply::error(503, "internal"));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut harness, "the older page", |_| message_pages(&api) >= 2);
        crate::app::testkit::wait_until_idle(&mut harness);
        harness.run_steps(4);
        assert!(harness.query_by_label("Neue Nachrichten").is_none());
        harness.get_by_label("Nachricht 120");
    }

    /// Whoever sends a message while older pages load stays at the end.
    #[test]
    fn going_to_the_latest_messages_ends_the_search_for_the_read_position() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("unread-seek-latest");
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = parking_lot::Mutex::new(held);
        let api = long_history(move |n, rows| {
            if n == 1 {
                // Until the test lets go.
                let _ = held.lock().recv();
                rows(21..=70)
            } else {
                rows(1..=20)
            }
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut harness, "the older page", |_| message_pages(&api) >= 2);
        super::chat_state(&harness.ctx)
            .lock()
            .panes
            .get_mut(&ALLGEMEIN.parse().expect("id"))
            .expect("the pane")
            .to_latest = true;
        harness.run_steps(2);
        drop(release);
        crate::app::testkit::wait_until_idle(&mut harness);
        harness.get_by_label("Nachricht 120");
        assert!(harness.query_by_label("Neue Nachrichten").is_none());
    }

    /// A failed older page says so above the first row, not over its day.
    #[test]
    fn a_failed_older_page_leaves_room_for_the_first_row() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        let _config = TempConfig::new("older-failed");
        let pages = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let asked = pages.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                if asked.fetch_add(1, std::sync::atomic::Ordering::AcqRel) > 0 {
                    return Some(Reply::error(503, "internal"));
                }
                let page: Vec<_> = (1..=30)
                    .map(|n| history_message(n, &format!("Nachricht {n}")))
                    .collect();
                Some(Reply::json(json!({"messages": page, "has_more": true})))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Nachricht 30");
        harness.run_steps(4);
        harness.key_press(egui::Key::Home);
        wait_for_label(&mut harness, "Erneut laden");
        harness.run_steps(4);
        let retry = harness.get_by_label("Erneut laden").rect();
        let first = harness.get_by_label("Nachricht 1").rect();
        // The day divider (38) and the name line lie between them.
        assert!(
            retry.bottom() <= first.top() - 38.0 - 19.0,
            "{retry:?} {first:?}"
        );
    }

    /// A search hit's text is selectable and still opens the hit on a
    /// click, as the hit's button does around it.
    #[test]
    fn a_click_on_a_search_hit_text_opens_it() {
        use crate::app::testkit::{ALLGEMEIN, HOME};
        use egui::accesskit::Role;
        let _config = TempConfig::new("search-hit-text");
        let hit = "00000000-0000-4000-8000-0000000000e1";
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages/search") => {
                Some(Reply::json(json!({
                    "messages": [{
                        "id": hit,
                        "channel_id": ALLGEMEIN,
                        "author": {
                            "id": "00000000-0000-4000-8000-00000000007c",
                            "name": "Jonas",
                            "avatar_url": null
                        },
                        "content": "Film oder Spiel heute?",
                        "created_at": "2026-11-05T16:21:00Z",
                        "edited_at": null,
                        "revision": 0,
                        "created_order": 1,
                    }],
                    "has_more": false
                })))
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                Some(Reply::json(json!({"messages": [], "has_more": false})))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut harness, "the search field", |h| {
            h.query_by_role_and_label(Role::TextInput, "Suchen")
                .is_some()
        });
        harness
            .get_by_role_and_label(Role::TextInput, "Suchen")
            .focus();
        harness.step();
        harness
            .get_by_role_and_label(Role::TextInput, "Suchen")
            .type_text("Film");
        wait_for_label(
            &mut harness,
            "Zur Nachricht von Jonas: Film oder Spiel heute?",
        );
        harness.run_steps(2);
        click_role(&mut harness, Role::Label, "Film oder Spiel heute?");
        let context = format!("GET /channels/{ALLGEMEIN}/messages/{hit}/context");
        wait_for(&mut harness, "the hit in its context", |_| {
            api.saw(&context)
        });
    }

    /// The workspace where Lena may write: the composer is there.
    fn writable(api_name: &str) -> (TempConfig, FakeApi) {
        let config = TempConfig::new(api_name);
        let api = FakeApi::start(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
                list.push(json!("send_files"));
            }
            if let Some(list) = reply.body.as_array_mut() {
                for server in list {
                    if let Some(list) = server["permissions"].as_array_mut() {
                        list.push(json!("send_messages"));
                    }
                }
            }
            Some(reply)
        });
        (config, api)
    }

    /// GEL-143: a conversation opened from the sidebar takes what is typed
    /// next, without a click into its composer.
    #[test]
    fn an_opened_conversation_takes_the_keyboard() {
        let (_config, api) = writable("open-focus");
        let spiele = "00000000-0000-4000-8000-0000000000c3";
        let home = crate::app::testkit::HOME;
        let mut harness = launcher(&api, &format!("/s/{home}/c/{spiele}"));
        wait_for_label(&mut harness, "Nachricht an #spiele");
        click(&mut harness, "allgemein");
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        assert!(
            harness.get_by_label("Nachricht an #allgemein").is_focused(),
            "the composer has the keyboard"
        );
        harness.event(egui::Event::Text("Hallo".into()));
        harness.run_steps(2);
        assert_eq!(
            crate::screens::chat::chat_state(&harness.ctx)
                .lock()
                .composers
                .values()
                .map(|c| c.draft.as_str())
                .filter(|draft| !draft.is_empty())
                .collect::<Vec<_>>(),
            ["Hallo"]
        );
    }

    /// GEL-483: after Esc took the keyboard out of the composer, the next
    /// letter typed lands in it again, in the app with its shell around it;
    /// the shell's Alt+↓ still moves to the next channel. (Alt+↓ carries no
    /// text, so it says nothing about the composer: no key that types is
    /// taken by the shell on a chat page.)
    #[test]
    fn a_letter_typed_after_escape_lands_in_the_composer() {
        let (_config, api) = writable("type-to-composer");
        let home = crate::app::testkit::HOME;
        let allgemein = crate::app::testkit::ALLGEMEIN;
        let mut harness = launcher(&api, &format!("/s/{home}/c/{allgemein}"));
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        assert!(!harness.get_by_label("Nachricht an #allgemein").is_focused());
        harness.input_mut().events.extend([
            egui::Event::Key {
                key: egui::Key::H,
                physical_key: Some(egui::Key::H),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            },
            egui::Event::Text("H".into()),
        ]);
        harness.run_steps(2);
        assert!(harness.get_by_label("Nachricht an #allgemein").is_focused());
        let drafts = |harness: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            crate::screens::chat::chat_state(&harness.ctx)
                .lock()
                .composers
                .values()
                .map(|c| c.draft.clone())
                .filter(|draft| !draft.is_empty())
                .collect::<Vec<_>>()
        };
        assert_eq!(drafts(&harness), ["H"]);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
        crate::app::testkit::wait_until(&mut harness, "the next channel", |h| {
            h.state_mut().app().expect("app").nav().route().path()
                != format!("/s/{home}/c/{allgemein}")
        });
    }

    /// GEL-483: in a call with push-to-talk on V and the microphone on, the
    /// window follows V: it opens the microphone and types nothing, and a
    /// letter typed while V is held does not take the keyboard (which would
    /// close the microphone). Muted, the window does not follow V, and "v"
    /// lands in the composer like any letter.
    #[test]
    fn in_a_call_the_push_to_talk_key_talks_instead_of_typing() {
        let (_config, api) = writable("type-to-composer-ptt");
        let home = crate::app::testkit::HOME;
        let allgemein = crate::app::testkit::ALLGEMEIN;
        let mut harness = launcher(&api, &format!("/s/{home}/c/{allgemein}"));
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        crate::screens::settings::prefs::update(&harness.ctx, |p| {
            p.voice_input = "ptt".into();
            p.ptt_key = "KeyV".into();
            p.ptt_key_label = "V".into();
        });
        let call = harness.state_mut().app().expect("app").call().clone();
        let in_call = |muted: bool| gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(home.parse().unwrap()),
            channel: Some(uuid::Uuid::from_u128(0xb1)),
            muted,
            ..gelabber_call::CallState::default()
        };
        call.set_state(in_call(false));
        call.set_settings(crate::screens::voice::sync::settings(
            &crate::screens::settings::prefs::get(&harness.ctx),
        ));
        wait_for_label(&mut harness, "Verlassen");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        let field = "Nachricht an #allgemein";
        assert!(!harness.get_by_label(field).is_focused());
        let key = |key: egui::Key, pressed: bool| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let drafts = |harness: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            crate::screens::chat::chat_state(&harness.ctx)
                .lock()
                .composers
                .values()
                .map(|c| c.draft.clone())
                .filter(|draft| !draft.is_empty())
                .collect::<Vec<_>>()
        };
        harness
            .input_mut()
            .events
            .extend([key(egui::Key::V, true), egui::Event::Text("v".into())]);
        harness.run_steps(2);
        assert!(call.push_to_talk_held(), "V talks");
        assert!(!harness.get_by_label(field).is_focused(), "V types nothing");
        harness
            .input_mut()
            .events
            .extend([key(egui::Key::H, true), egui::Event::Text("h".into())]);
        harness.run_steps(2);
        assert!(
            !harness.get_by_label(field).is_focused(),
            "a letter while V is held"
        );
        assert!(call.push_to_talk_held(), "the microphone stays open");
        harness
            .input_mut()
            .events
            .extend([key(egui::Key::H, false), key(egui::Key::V, false)]);
        harness.run_steps(2);
        assert!(!call.push_to_talk_held());
        assert!(drafts(&harness).is_empty());

        call.set_state(in_call(true));
        harness.run_steps(2);
        harness
            .input_mut()
            .events
            .extend([key(egui::Key::V, true), egui::Event::Text("v".into())]);
        harness.run_steps(2);
        assert!(harness.get_by_label(field).is_focused(), "muted, V types");
        assert_eq!(drafts(&harness), ["v"]);
    }

    /// A picker left open closes with its page: back (Alt+←) and forward
    /// again find the composer without it, the draft kept.
    #[test]
    fn a_picker_closes_when_the_route_changes() {
        let (_config, api) = writable("picker-route");
        let spiele = "00000000-0000-4000-8000-0000000000c3";
        let home = crate::app::testkit::HOME;
        let mut harness = launcher(&api, &format!("/s/{home}/c/{spiele}"));
        wait_for_label(&mut harness, "Nachricht an #spiele");
        click(&mut harness, "allgemein");
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        click(&mut harness, "Emoji einfügen");
        wait_for(&mut harness, "the picker", |h| {
            h.query_all_by_label("Emoji einfügen").count() > 1
        });
        harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowLeft);
        wait_for_label(&mut harness, "Nachricht an #spiele");
        harness.run_steps(4);
        assert_eq!(harness.query_all_by_label("Emoji einfügen").count(), 1);
        harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowRight);
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        assert_eq!(
            harness.query_all_by_label("Emoji einfügen").count(),
            1,
            "closed with its page"
        );
    }

    /// In English the conversation and its emoji picker speak English
    /// (the picker's names: `emoji::tests`).
    #[test]
    fn the_conversation_speaks_english() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let _config = TempConfig::new("chat-english");
        let api = FakeApi::start(true, |method, path, _| {
            if let Some(account) = crate::app::testkit::english_account(method, path) {
                return Some(account);
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            Some(reply)
        });
        let home = crate::app::testkit::HOME;
        let allgemein = crate::app::testkit::ALLGEMEIN;
        let mut harness = launcher(&api, &format!("/s/{home}/c/{allgemein}"));
        wait_for_label(&mut harness, "Message #allgemein");
        harness.get_by_label("Search");
        assert!(harness.query_by_label("Nachricht an #allgemein").is_none());
        harness.run_steps(4);
        click(&mut harness, "Insert emoji");
        // The picker's title is the button's label.
        wait_for(&mut harness, "the picker", |h| {
            h.query_all_by_label("Insert emoji").count() > 1
        });
    }

    /// GEL-278: the open channel deleted elsewhere says so in a toast and
    /// leaves for the server's first text channel; the page shows no
    /// status code on the way.
    #[test]
    fn a_deleted_open_channel_leaves_for_the_first_channel_with_a_toast() {
        use crate::app::testkit::{
            ALLGEMEIN, EPOCH, HOME, wait_for_path, wait_for_text, wait_until_idle,
        };
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        // #musik, the last channel of Plaudern.
        const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
        let _config = TempConfig::new("chat-channel-deleted");
        let deleted = Arc::new(AtomicBool::new(false));
        let gone = deleted.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            if gone.load(Ordering::SeqCst) && path == format!("/channels/{MUSIK}/messages") {
                return Some(Reply::error(404, "not_found"));
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            if gone.load(Ordering::SeqCst)
                && let Some(list) = reply
                    .body
                    .get_mut("channels")
                    .and_then(|c| c.as_array_mut())
            {
                list.retain(|c| c["id"] != MUSIK);
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{MUSIK}"));
        wait_for(&mut harness, "#musik and its topic", |h| {
            h.query_by_label("Nachricht an #musik").is_some()
                && api.gateway.subscribed(HOME, Some(MUSIK))
        });
        wait_until_idle(&mut harness);
        deleted.store(true, Ordering::SeqCst);
        api.gateway
            .push(json!({"op": "e", "t": "e", "s": HOME, "n": 1, "ep": EPOCH,
                                "d": {"k": "a", "channel_deleted": MUSIK}}));
        wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_text(&mut harness, "Dieser Kanal wurde gelöscht.");
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        wait_until_idle(&mut harness);
        assert!(harness.query_by_label_contains("404").is_none());
        assert!(harness.query_by_label_contains("not_found").is_none());
    }
}
