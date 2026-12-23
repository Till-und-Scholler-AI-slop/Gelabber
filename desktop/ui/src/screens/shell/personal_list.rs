//! What each member arranges in a server's channel list for themselves
//! (GEL-182): muted channels hidden, channels pinned, people in voice
//! channels as avatars only. Per account and server, on this device only
//! (web/src/servers/listOptions.ts).

use std::collections::HashMap;

use egui::{Context, Id};
use gelabber_client::rank::Direction;
use gelabber_client::{Channel, ServerDetail, SettingScope};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::channel_sidebar::{Listed, listed};
use super::overlays::notify;
use crate::app::AppCtx;
use crate::platform::account_file::AccountFile;
use crate::route::Route;
use crate::screens::voice::session;

static FILE: AccountFile = AccountFile::new("channel-list-options.json");

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub hide_muted: bool,
    /// Who is in a voice channel shows as avatars, however few they are.
    pub avatars_only: bool,
    /// The pinned channels in their own order. One the user no longer sees
    /// keeps its place, in case they see it again.
    pub pinned: Vec<Uuid>,
}

type Servers = HashMap<Uuid, Options>;

/// One account's; loaded again whenever another account asks.
#[derive(Clone, Default)]
struct Store {
    account: Option<Uuid>,
    servers: Servers,
}

fn with_servers<R>(ctx: &Context, account: Uuid, f: impl FnOnce(&mut Servers) -> R) -> R {
    ctx.data_mut(|d| {
        let store = d.get_temp_mut_or_default::<Store>(Id::unique("gelabber-channel-list-options"));
        if store.account != Some(account) {
            *store = Store {
                account: Some(account),
                servers: serde_json::from_value(FILE.load(account)).unwrap_or_default(),
            };
        }
        f(&mut store.servers)
    })
}

pub(super) fn options(ctx: &Context, account: Uuid, server: Uuid) -> Options {
    with_servers(ctx, account, |servers| {
        servers.get(&server).cloned().unwrap_or_default()
    })
}

pub(super) fn change(
    ctx: &Context,
    account: Uuid,
    server: Uuid,
    change: impl FnOnce(&mut Options),
) {
    let value = with_servers(ctx, account, |servers| {
        change(servers.entry(server).or_default());
        json!(servers)
    });
    FILE.save(account, Some(value));
    ctx.request_repaint();
}

/// A pinned channel's new place: after another one, or first.
#[derive(Clone, Copy, Debug)]
pub(super) struct PinMove {
    pub id: Uuid,
    pub after: Option<Uuid>,
}

impl PinMove {
    /// One place up or down among the pins the list shows; `None` at their
    /// end.
    pub(super) fn step(shown: &[Uuid], id: Uuid, direction: Direction) -> Option<Self> {
        let at = shown.iter().position(|other| *other == id)?;
        let after = match direction {
            Direction::Up => at.checked_sub(1)?.checked_sub(1).map(|i| shown[i]),
            Direction::Down => Some(*shown.get(at + 1)?),
        };
        Some(Self { id, after })
    }

    pub(super) fn make(self, pinned: &mut Vec<Uuid>) {
        pinned.retain(|other| *other != self.id);
        let before = pinned.iter().position(|other| Some(*other) == self.after);
        pinned.insert(before.map_or(0, |at| at + 1), self.id);
    }
}

/// A server's channel list as the user has it.
pub(super) struct Personal {
    pub account: Uuid,
    pub options: Options,
    /// The pinned channels that the list shows, from top to bottom.
    pub pinned: Vec<Uuid>,
    /// The channels that do not stand in the place they have for everyone:
    /// the pinned and the hidden ones.
    pub unseen: Vec<Uuid>,
}

impl Personal {
    pub(super) fn of(ctx: &Context, app: &AppCtx, detail: &ServerDetail) -> Self {
        let account = app.client.with_state(|s| s.me().map(|me| me.id));
        let account = account.unwrap_or_default();
        let options = options(ctx, account, detail.server.id);
        let hidden = if options.hide_muted {
            hidden(ctx, app, detail)
        } else {
            Vec::new()
        };
        let shown = |id: &Uuid| !hidden.contains(id) && detail.channels.iter().any(|c| c.id == *id);
        let pinned = options.pinned.iter().copied().filter(shown).collect();
        let unseen = [&options.pinned[..], &hidden].concat();
        Self {
            account,
            options,
            pinned,
            unseen,
        }
    }

    /// The list below the pinned channels. A category stays without its
    /// channels, the voice heading goes with its last one.
    pub(super) fn rest<'a>(&self, detail: &'a ServerDetail) -> Vec<Listed<'a>> {
        let mut rest = listed(detail);
        rest.retain(|item| !matches!(item, Listed::Channel(c) if self.unseen.contains(&c.id)));
        let heading = rest.iter().position(|i| matches!(i, Listed::Section));
        if let Some(at) = heading
            && !matches!(rest.get(at + 1), Some(Listed::Channel(_)))
        {
            rest.remove(at);
        }
        rest
    }

    /// Every channel in the order the user sees them, folded or not.
    pub(super) fn order(&self, detail: &ServerDetail) -> Vec<Uuid> {
        let rest = self.rest(detail);
        let rest = rest.iter().filter_map(|item| match item {
            Listed::Channel(channel) => Some(channel.id),
            _ => None,
        });
        self.pinned.iter().copied().chain(rest).collect()
    }
}

/// The channels muted by themselves or through their category, whatever
/// their server's mute, but for those with a mention, the open one, the own
/// call's and those with people in them.
fn hidden(ctx: &Context, app: &AppCtx, detail: &ServerDetail) -> Vec<Uuid> {
    let server = detail.server.id;
    let now = chrono::Utc::now();
    let open = match app.nav.route() {
        Route::Channel(_, channel) => Some(*channel),
        _ => None,
    };
    // An open post is its forum's.
    let open = open.map(|channel| app.client.with_state(|s| s.listed_channel(channel)));
    let own_voice = session::own_seat(app, server).map(|(channel, _, _)| channel);
    let call = app.call.state();
    let (hidden, ends) = app.client.with_state(|s| {
        let mut ends = Vec::new();
        let mut muted = |scope, id| {
            let own = notify::setting_of(s, scope, id);
            let muted = own.is_muted(now);
            ends.extend(own.until.filter(|_| muted));
            (muted, own.level.is_some())
        };
        let mut is_muted = |channel: &Channel| match muted(SettingScope::Channel, channel.id) {
            (true, _) => true,
            // A level of its own takes a channel out of its category's mute.
            (false, true) => false,
            (false, false) => channel
                .category_id
                .is_some_and(|id| muted(SettingScope::Category, id).0),
        };
        let stays = |id: Uuid| {
            [open, own_voice].contains(&Some(id))
                || s.channel_badge(id, now).count > 0
                || !session::occupants(s, &call, server, id, true).is_empty()
        };
        let channels = detail.channels.iter();
        let hidden: Vec<Uuid> = channels
            .filter(|channel| is_muted(channel) && !stays(channel.id))
            .map(|channel| channel.id)
            .collect();
        (hidden, ends)
    });
    // They come back when their mute ends.
    if let Some(end) = ends.into_iter().min() {
        ctx.request_repaint_after((end - now).to_std().unwrap_or_default());
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    #[test]
    fn options_are_kept_per_account_and_server() {
        let _config = TempConfig::new("channel-list-options");
        let [ada, bob, home, other, a] = std::array::from_fn(|n| Uuid::from_u128(n as u128 + 1));
        let ctx = Context::default();
        change(&ctx, ada, home, |o| o.hide_muted = true);
        change(&ctx, ada, home, |o| o.pinned.push(a));
        change(&ctx, ada, other, |o| o.avatars_only = true);
        let expected = Options {
            hide_muted: true,
            avatars_only: false,
            pinned: vec![a],
        };
        let restarted = Context::default();
        for ctx in [&ctx, &restarted] {
            assert_eq!(options(ctx, ada, home), expected);
            assert!(options(ctx, ada, other).avatars_only);
            assert_eq!(options(ctx, bob, home), Options::default());
        }
    }

    /// b is pinned, but not in the list right now.
    #[test]
    fn a_pin_steps_past_the_pins_the_list_does_not_show() {
        let [a, b, c, d] = std::array::from_fn(|n| Uuid::from_u128(n as u128 + 1));
        let after = |id, direction| {
            let mut pinned = vec![a, b, c, d];
            PinMove::step(&[a, c, d], id, direction)?.make(&mut pinned);
            Some(pinned)
        };
        assert_eq!(after(c, Direction::Up), Some(vec![c, a, b, d]));
        assert_eq!(after(d, Direction::Up), Some(vec![a, d, b, c]));
        assert_eq!(after(a, Direction::Down), Some(vec![b, c, a, d]));
        assert_eq!(after(a, Direction::Up), None);
        assert_eq!(after(d, Direction::Down), None);
    }
}
