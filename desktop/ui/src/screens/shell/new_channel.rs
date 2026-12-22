//! Creating a channel (GEL-178, web servers/newChannel.ts): the name a copy
//! starts with, whether a name is in use already, and where the app goes
//! once the channel is there.

use gelabber_client::{Channel, ChannelKind, NewChannel};
use uuid::Uuid;

use super::{channel_sidebar, dialogs, state};
use crate::app::AppCtx;
use crate::route::Route;
use crate::task::Pending;

/// Characters of a channel's name.
const NAME_MAX: usize = 100;

/// A channel on its way to the server.
pub struct Creating {
    server: Uuid,
    /// Where the user was then.
    from: Route,
    made: Pending<Option<Channel>>,
}

/// Whether another channel than `except` is called what `raw` is saved as,
/// whatever its kind and case.
pub(super) fn name_in_use(
    raw: &str,
    voice: bool,
    channels: &[Channel],
    except: Option<Uuid>,
) -> bool {
    let name = if voice {
        raw.trim().to_lowercase()
    } else {
        dialogs::slug(raw)
    };
    !name.is_empty()
        && channels
            .iter()
            .any(|ch| Some(ch.id) != except && ch.name().to_lowercase() == name)
}

/// The name a copy of `source` starts with: "-2" after a text channel's,
/// " 2" after a voice channel's, or the next number that is free.
pub(super) fn copy_name(source: &Channel, channels: &[Channel]) -> String {
    let voice = source.kind == ChannelKind::Voice;
    let gap = if voice { ' ' } else { '-' };
    let mut n = 2;
    loop {
        let end = format!("{gap}{n}");
        let start = source.name().chars().take(NAME_MAX - end.len());
        let name: String = start.chain(end.chars()).collect();
        if !name_in_use(&name, voice, channels, None) {
            return name;
        }
        n += 1;
    }
}

pub(super) fn create(ctx: &egui::Context, app: &AppCtx, server: Uuid, new: NewChannel) {
    let client = app.client.clone();
    let creating = Creating {
        server,
        from: app.nav.route().clone(),
        made: Pending::spawn(app.client, async move {
            client.create_channel(server, new).await
        }),
    };
    state::with(ctx, |s| s.creating_channel = Some(creating));
}

/// Once the server has the new channel: a text channel opens, a voice
/// channel is shown in the channel list. Neither once the user has gone
/// elsewhere.
pub(super) fn settle(ctx: &egui::Context, app: &mut AppCtx) {
    let Some((Creating { server, from, .. }, channel)) = state::with(ctx, |s| {
        let made = s.creating_channel.as_ref()?.made.take()?;
        Some((s.creating_channel.take()?, made?))
    }) else {
        return;
    };
    if *app.nav.route() != from {
        return;
    }
    if channel.kind == ChannelKind::Voice {
        channel_sidebar::show_channel(ctx, app, server, channel.id);
    } else {
        app.nav.navigate(&Route::Channel(server, channel.id).path());
    }
}
