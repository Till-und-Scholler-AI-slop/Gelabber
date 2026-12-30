//! Creating a channel (GEL-178, web servers/newChannel.ts): the name a copy
//! starts with, whether a name is in use already, and where the app goes
//! once the channel is there.

use gelabber_client::{Channel, ChannelKind, NewChannel, ServerDetail};
use uuid::Uuid;

use super::{channel_dialog, state};
use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::layout;
use crate::task::Pending;
use crate::widgets::modal;

/// Characters of a channel's name.
const NAME_MAX: usize = 100;

/// A channel that is not there yet, as the channel list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub kind: ChannelKind,
    /// As the server keeps it; empty until something is typed.
    pub name: String,
    pub category: Option<Uuid>,
    pub private: bool,
}

/// The channel being created in `detail`: that of the open dialog, or the
/// one on its way until the list has it.
pub(super) fn draft(ctx: &egui::Context, detail: &ServerDetail) -> Option<Draft> {
    let server = detail.server.id;
    channel_dialog::open_draft(ctx, server).or_else(|| {
        state::with(ctx, |s| {
            let creating = s.creating_channel.as_ref()?;
            let draft = creating.draft.clone()?;
            (creating.server == server && !draft.landed(detail)).then_some(draft)
        })
    })
}

impl Draft {
    /// The list has a channel like this one.
    pub(super) fn landed(&self, detail: &ServerDetail) -> bool {
        name_in_use(&self.name, self.kind, &detail.channels, None)
    }
}

/// A channel on its way to the server.
pub struct Creating {
    server: Uuid,
    /// Where the user was then.
    from: Route,
    /// The pass that drew the dialog last.
    asked_in: u64,
    draft: Option<Draft>,
    made: Pending<Option<Channel>>,
}

/// A new voice channel the channel list is to show (web `useNewInList`),
/// once it is drawn and has the channel.
pub struct NewInList {
    server: Uuid,
    channel: Uuid,
    from: Route,
}

/// Whether another channel than `except` is called what `raw` is saved as,
/// whatever its kind and case.
pub(super) fn name_in_use(
    raw: &str,
    kind: ChannelKind,
    channels: &[Channel],
    except: Option<Uuid>,
) -> bool {
    let name = if kind == ChannelKind::Voice {
        raw.trim().to_lowercase()
    } else {
        channel_dialog::slug(raw)
    };
    !name.is_empty()
        && channels
            .iter()
            .any(|ch| Some(ch.id) != except && ch.name().to_lowercase() == name)
}

/// The name a copy of `source` starts with: " 2" after a voice channel's,
/// "-2" after any other's, or the next number that is free.
pub(super) fn copy_name(source: &Channel, channels: &[Channel]) -> String {
    let gap = match source.kind {
        ChannelKind::Voice => ' ',
        _ => '-',
    };
    let mut n = 2;
    loop {
        let end = format!("{gap}{n}");
        let start = source.name().chars().take(NAME_MAX - end.len());
        let name: String = start.chain(end.chars()).collect();
        if !name_in_use(&name, source.kind, channels, None) {
            return name;
        }
        n += 1;
    }
}

pub(super) fn create(
    ctx: &egui::Context,
    app: &AppCtx,
    server: Uuid,
    new: NewChannel,
    draft: Option<Draft>,
) {
    let client = app.client.clone();
    let creating = Creating {
        server,
        from: app.nav.route().clone(),
        asked_in: ctx.cumulative_pass_nr(),
        draft,
        made: Pending::spawn(app.client, async move {
            client.create_channel(server, new).await
        }),
    };
    state::with(ctx, |s| s.creating_channel = Some(creating));
}

/// Once the server has the new channel: a text channel or forum opens, a voice
/// channel is to be shown in the channel list. Neither once the user has
/// gone elsewhere, nor the row once a dialog has opened.
pub(super) fn settle(ctx: &egui::Context, app: &mut AppCtx) {
    let asked_in = state::with(ctx, |s| s.creating_channel.as_ref().map(|c| c.asked_in));
    // In the pass after its last one the dialog still counts as open: egui
    // takes the focus from every widget under it that is drawn (GEL-735).
    if asked_in.is_some_and(|pass| ctx.cumulative_pass_nr() <= pass + 1) {
        ctx.request_repaint();
        return;
    }
    let covered = super::dialog_open(ctx) || super::overlays::is_open(ctx) || modal::any_open(ctx);
    let made = state::with(ctx, |s| {
        let made = s.creating_channel.as_ref()?.made.take()?;
        Some((s.creating_channel.take()?, made?))
    });
    if let Some((Creating { server, from, .. }, channel)) = made
        && *app.nav.route() == from
    {
        if channel.kind == ChannelKind::Voice {
            let new = NewInList {
                server,
                channel: channel.id,
                from,
            };
            state::with(ctx, |s| s.new_in_list = Some(new));
            if !covered && layout::channels_narrow(ctx.content_rect().width()) {
                layout::set_collapsed(ctx, false);
            }
        } else {
            app.nav.navigate(&Route::Channel(server, channel.id).path());
        }
    }
    state::with(ctx, |s| {
        s.new_in_list
            .take_if(|new| covered || new.from != *app.nav.route());
    });
}

/// The new voice channel to show in the list of `detail`, handed out once.
pub(super) fn take_new_in_list(ctx: &egui::Context, detail: &ServerDetail) -> Option<Uuid> {
    state::with(ctx, |s| {
        s.new_in_list.take_if(|new| {
            new.server == detail.server.id && detail.channels.iter().any(|c| c.id == new.channel)
        })
    })
    .map(|new| new.channel)
}
