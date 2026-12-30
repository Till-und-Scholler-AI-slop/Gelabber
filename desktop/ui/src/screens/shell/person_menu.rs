//! The person menu (GEL-313, web `personMenuEntries`): one list of what
//! can be done to someone, the same wherever their name appears (a
//! message's author, avatar or @mention, a member row, a DM row, a voice
//! card). [`person_menu_entries`] is a pure function of a [`Context`];
//! `row_menu` draws it as the menu of [`super::row_menu::Owner::Person`] and
//! below a conversation's own entries, the voice card under its voice
//! entries. [`run`] does what an entry stands for.

use egui::Context as Egui;
use gelabber_client::{FriendAction, FriendTarget, Permission, Relation};
use gelabber_i18n::{blocks, chat, discovery, friends, members, shell};
use uuid::Uuid;

use super::overlays::{self, Question};
use crate::app::AppCtx;
use crate::icons::Icon;

/// Where the menu opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// A message's author, avatar or @mention in a server channel.
    ServerChannel,
    /// The same in a DM.
    Dm,
    MemberList,
    /// A DM's row: its menu is the conversation's, the person's entries
    /// below its own.
    DmRow,
    Voice,
}

impl Surface {
    /// A server's context: its moderation may follow.
    fn in_server(self) -> bool {
        matches!(self, Self::ServerChannel | Self::MemberList | Self::Voice)
    }
}

/// What the entries depend on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    /// The viewer's own person.
    pub own: bool,
    /// A deleted account: no menu at all.
    pub deleted: bool,
    /// A bot (GEL-292): it takes no messages or friend requests, its server
    /// answers for it, and it is deleted in the settings, not kicked or
    /// banned.
    pub bot: bool,
    /// `None` while the friend list is not read: no friendship entry.
    pub relation: Option<Relation>,
    /// The viewer blocks them.
    pub blocked: bool,
    /// The viewer gave them a nickname.
    pub nickname: bool,
    pub surface: Surface,
    /// The viewer may write in the open server channel ("Erwähnen").
    pub can_write: bool,
    /// The member profile's moderation: kick, ban and timeouts, for a
    /// member ranked below the viewer.
    pub moderate: bool,
    /// Their timeout runs: "Auszeit aufheben".
    pub timed_out: bool,
    /// They have a nickname in the server (GEL-91): "Spitznamen
    /// zurücksetzen".
    pub server_nickname: bool,
}

/// What an entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Profile,
    Message,
    Mention,
    AddFriend,
    Accept,
    Withdraw,
    Unfriend,
    SetNickname,
    RemoveNickname,
    Block,
    Unblock,
    Report,
    Timeout,
    LiftTimeout,
    ResetNickname,
    Kick,
    Ban,
}

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Self::Profile => shell::participant_profile(),
            Self::Message => friends::action_message(),
            Self::Mention => chat::mention_list_label(),
            Self::AddFriend => friends::card_add(),
            Self::Accept => friends::card_incoming(),
            Self::Withdraw => discovery::actions_withdraw(),
            Self::Unfriend => friends::action_unfriend(),
            Self::SetNickname => friends::nickname_set(),
            Self::RemoveNickname => friends::nickname_remove(),
            Self::Block => blocks::action_block(),
            Self::Unblock => blocks::action_unblock(),
            Self::Report => members::profile_report(),
            Self::Timeout => members::moderation_timeout(),
            Self::LiftTimeout => members::moderation_timeout_lift(),
            Self::ResetNickname => members::moderation_nickname_reset(),
            Self::Kick => members::moderation_kick(),
            Self::Ban => members::moderation_ban(),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Profile => Icon::Users,
            Self::Message => Icon::Chat,
            Self::Mention => Icon::ChatLines,
            Self::AddFriend => Icon::Plus,
            Self::Accept => Icon::Check,
            Self::Withdraw | Self::Unfriend => Icon::Close,
            Self::SetNickname => Icon::Pencil,
            Self::RemoveNickname | Self::ResetNickname => Icon::Trash,
            Self::Block | Self::Unblock | Self::Ban => Icon::Ban,
            Self::Report => Icon::Flag,
            Self::Timeout | Self::LiftTimeout => Icon::Clock,
            Self::Kick => Icon::Trash,
        }
    }

    /// Not needed every day: a menu keeps it under "Mehr".
    pub fn rare(self) -> bool {
        matches!(
            self,
            Self::Unfriend
                | Self::SetNickname
                | Self::RemoveNickname
                | Self::Block
                | Self::Unblock
                | Self::Report
        )
    }

    /// Drawn in the danger colour, as the profile's buttons are.
    pub fn danger(self) -> bool {
        matches!(self, Self::Kick | Self::Ban)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Act(Act),
    Separator,
}

/// The menu's entries, in the contract's order: profile, message, mention,
/// friendship, nickname, block, report, then moderation after a separator.
pub fn person_menu_entries(cx: &Context) -> Vec<Entry> {
    if cx.deleted {
        return Vec::new();
    }
    let mut out = vec![Entry::Act(Act::Profile)];
    if cx.own {
        return out;
    }
    if !cx.blocked && !cx.bot {
        out.push(Entry::Act(Act::Message));
    }
    if cx.surface == Surface::ServerChannel && cx.can_write {
        out.push(Entry::Act(Act::Mention));
    }
    if !cx.blocked
        && !cx.bot
        && let Some(relation) = cx.relation
    {
        out.push(Entry::Act(match relation {
            Relation::None => Act::AddFriend,
            Relation::Incoming => Act::Accept,
            Relation::Outgoing => Act::Withdraw,
            Relation::Friend => Act::Unfriend,
        }));
    }
    if cx.relation == Some(Relation::Friend) && !cx.blocked {
        out.push(Entry::Act(Act::SetNickname));
    }
    if cx.nickname {
        out.push(Entry::Act(Act::RemoveNickname));
    }
    out.push(Entry::Act(if cx.blocked {
        Act::Unblock
    } else {
        Act::Block
    }));
    if !cx.bot {
        out.push(Entry::Act(Act::Report));
    }
    if cx.surface.in_server() && cx.moderate {
        out.push(Entry::Separator);
        out.push(Entry::Act(Act::Timeout));
        if cx.timed_out {
            out.push(Entry::Act(Act::LiftTimeout));
        }
        if cx.server_nickname {
            out.push(Entry::Act(Act::ResetNickname));
        }
        if !cx.bot {
            out.push(Entry::Act(Act::Kick));
            out.push(Entry::Act(Act::Ban));
        }
    }
    out
}

/// Whom a menu is about, and where it opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub user: Uuid,
    /// The account's name: questions, reports and mentions use it, never
    /// the nickname.
    pub name: String,
    pub deleted: bool,
    pub surface: Surface,
    /// The server of the place, if any.
    pub server: Option<Uuid>,
    /// The open server channel whose composer "Erwähnen" writes into, when
    /// the viewer may write there.
    pub write_in: Option<Uuid>,
}

impl Person {
    pub fn new(user: Uuid, name: impl Into<String>, surface: Surface) -> Self {
        Self {
            user,
            name: name.into(),
            deleted: false,
            surface,
            server: None,
            write_in: None,
        }
    }

    pub fn in_server(self, server: Option<Uuid>) -> Self {
        Self { server, ..self }
    }

    pub fn write_in(self, channel: Option<Uuid>) -> Self {
        Self {
            write_in: channel,
            ..self
        }
    }

    pub fn deleted(self, deleted: bool) -> Self {
        Self { deleted, ..self }
    }
}

/// The menu's context from what the client holds now.
pub fn context(ctx: &Egui, app: &AppCtx, person: &Person) -> Context {
    let now = app.client.http().server_now();
    app.client.with_state(|s| {
        let me = s.me().map(|u| u.id);
        let member = person
            .server
            .and_then(|server| s.detail(server))
            .and_then(|detail| {
                let m = detail.members.iter().find(|m| m.user_id == person.user)?;
                Some((detail, m))
            });
        let moderate = member.is_some_and(|(detail, _)| {
            detail.server.can(Permission::ModerateMembers)
                && me.is_some_and(|me| {
                    gelabber_client::rank::outranks_member(me, person.user, detail)
                })
        });
        let timed_out = member
            .is_some_and(|(_, m)| crate::timeout::active(ctx, m.timeout_until, now).is_some());
        let server_nickname = member.is_some_and(|(_, m)| m.nickname.is_some());
        Context {
            own: me == Some(person.user),
            deleted: person.deleted,
            bot: member.is_some_and(|(_, m)| m.bot)
                || s.profiles.get(&(person.user, None)).is_some_and(|p| p.bot),
            relation: s.friends.as_ref().map(|f| f.relation(person.user)),
            blocked: s.blocks_user(person.user),
            nickname: s.nickname(person.user).is_some(),
            surface: person.surface,
            can_write: person.write_in.is_some(),
            moderate,
            timed_out,
            server_nickname,
        }
    })
}

/// The entries for `person` now.
pub fn entries(ctx: &Egui, app: &AppCtx, person: &Person) -> Vec<Entry> {
    person_menu_entries(&context(ctx, app, person))
}

/// Opens the profile of `user`: the member profile where they are a member
/// of `server`, else the user profile.
pub fn open_profile(ctx: &Egui, app: &AppCtx, server: Option<Uuid>, user: Uuid) {
    let member = server.filter(|server| {
        app.client.with_state(|s| {
            s.detail(*server)
                .is_some_and(|d| d.members.iter().any(|m| m.user_id == user))
        })
    });
    match member {
        Some(server) => overlays::open_member(ctx, server, user),
        None => overlays::open_user(ctx, user),
    }
}

/// Does what `act` stands for, to `person`.
pub fn run(ctx: &Egui, app: &mut AppCtx, person: &Person, act: Act) {
    let (user, name) = (person.user, person.name.as_str());
    let client = app.client;
    match act {
        Act::Profile => open_profile(ctx, app, person.server, user),
        Act::Message => super::friends::message(app, user),
        Act::Mention => {
            if let Some(channel) = person.write_in {
                crate::screens::chat::mention(ctx, channel, user, name);
            }
        }
        Act::AddFriend => client.send_friend_request(FriendTarget::User(user)),
        Act::Accept => client.friend_action(FriendAction::Accept, user),
        Act::Withdraw => client.friend_action(FriendAction::Withdraw, user),
        Act::Unfriend => overlays::ask(ctx, Question::remove_friend(user, name)),
        Act::SetNickname => overlays::open_nickname(ctx, app, user, name),
        Act::RemoveNickname => client.remove_nickname(user),
        Act::Block => overlays::ask(ctx, Question::block(user, name)),
        Act::Unblock => client.unblock_user(user),
        Act::Report => overlays::open_report(
            ctx,
            overlays::report::Target::Account {
                id: user,
                name: name.to_owned(),
                server: person.server,
            },
        ),
        Act::Timeout | Act::Kick | Act::Ban => {
            if let Some(server) = person.server {
                let question = match act {
                    Act::Timeout => Question::timeout(server, user, name),
                    Act::Kick => Question::kick(server, user, name),
                    _ => Question::ban(server, user, name),
                };
                overlays::ask(ctx, question);
            }
        }
        Act::LiftTimeout => {
            if let Some(server) = person.server {
                client.lift_timeout(server, user);
            }
        }
        Act::ResetNickname => {
            if let Some(server) = person.server {
                client.reset_server_nickname(server, user);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx(surface: Surface) -> Context {
        Context {
            own: false,
            deleted: false,
            bot: false,
            relation: Some(Relation::None),
            blocked: false,
            nickname: false,
            surface,
            can_write: false,
            moderate: false,
            timed_out: false,
            server_nickname: false,
        }
    }

    fn acts(cx: &Context) -> Vec<Option<Act>> {
        person_menu_entries(cx)
            .into_iter()
            .map(|e| match e {
                Entry::Act(act) => Some(act),
                Entry::Separator => None,
            })
            .collect()
    }

    use Act::*;

    #[test]
    fn a_stranger_can_be_written_to_befriended_blocked_and_reported() {
        assert_eq!(
            acts(&cx(Surface::Dm)),
            [Profile, Message, AddFriend, Block, Report].map(Some)
        );
    }

    #[test]
    fn the_friendship_entry_follows_the_relation() {
        for (relation, act) in [
            (Relation::None, AddFriend),
            (Relation::Incoming, Accept),
            (Relation::Outgoing, Withdraw),
        ] {
            let got = acts(&Context {
                relation: Some(relation),
                ..cx(Surface::MemberList)
            });
            assert_eq!(got, [Profile, Message, act, Block, Report].map(Some));
        }
        // Unknown until the friend list is read: none.
        let got = acts(&Context {
            relation: None,
            ..cx(Surface::MemberList)
        });
        assert_eq!(got, [Profile, Message, Block, Report].map(Some));
    }

    #[test]
    fn a_friend_gets_a_nickname_and_one_given_can_be_removed() {
        let friend = Context {
            relation: Some(Relation::Friend),
            ..cx(Surface::DmRow)
        };
        assert_eq!(
            acts(&friend),
            [Profile, Message, Unfriend, SetNickname, Block, Report].map(Some)
        );
        let named = Context {
            nickname: true,
            ..friend
        };
        assert_eq!(
            acts(&named),
            [
                Profile,
                Message,
                Unfriend,
                SetNickname,
                RemoveNickname,
                Block,
                Report
            ]
            .map(Some)
        );
        // The friendship ended: the nickname stays until removed.
        let ended = Context {
            relation: Some(Relation::None),
            ..named
        };
        assert_eq!(
            acts(&ended),
            [Profile, Message, AddFriend, RemoveNickname, Block, Report].map(Some)
        );
    }

    /// GEL-292: a bot takes no messages and no friend requests, its server
    /// deletes it instead of removing it, and whoever made it answers for it.
    #[test]
    fn a_bot_is_mentioned_blocked_and_timed_out_only() {
        let bot = Context {
            bot: true,
            can_write: true,
            moderate: true,
            ..cx(Surface::ServerChannel)
        };
        assert_eq!(
            acts(&bot).into_iter().flatten().collect::<Vec<_>>(),
            [Profile, Mention, Block, Timeout]
        );
    }

    #[test]
    fn mention_only_in_a_server_channel_one_may_write_in() {
        let writer = Context {
            can_write: true,
            ..cx(Surface::ServerChannel)
        };
        assert_eq!(
            acts(&writer),
            [Profile, Message, Mention, AddFriend, Block, Report].map(Some)
        );
        assert!(!acts(&cx(Surface::ServerChannel)).contains(&Some(Mention)));
        for surface in [Surface::Dm, Surface::MemberList, Surface::Voice] {
            let got = acts(&Context {
                can_write: true,
                ..cx(surface)
            });
            assert!(!got.contains(&Some(Mention)), "{surface:?}");
        }
    }

    #[test]
    fn ones_own_person_has_only_the_profile() {
        let own = Context {
            own: true,
            can_write: true,
            moderate: true,
            nickname: true,
            ..cx(Surface::ServerChannel)
        };
        assert_eq!(acts(&own), [Some(Profile)]);
    }

    #[test]
    fn a_deleted_account_has_no_menu() {
        let gone = Context {
            deleted: true,
            ..cx(Surface::ServerChannel)
        };
        assert!(person_menu_entries(&gone).is_empty());
    }

    #[test]
    fn someone_blocked_can_only_be_seen_unblocked_and_reported() {
        let blocked = Context {
            blocked: true,
            relation: Some(Relation::Friend),
            nickname: true,
            ..cx(Surface::Dm)
        };
        assert_eq!(
            acts(&blocked),
            [Profile, RemoveNickname, Unblock, Report].map(Some)
        );
    }

    #[test]
    fn moderation_follows_a_separator_in_a_server_only() {
        let moderator = Context {
            moderate: true,
            ..cx(Surface::MemberList)
        };
        assert_eq!(
            acts(&moderator),
            [
                Some(Profile),
                Some(Message),
                Some(AddFriend),
                Some(Block),
                Some(Report),
                None,
                Some(Timeout),
                Some(Kick),
                Some(Ban)
            ]
        );
        let timed_out = Context {
            timed_out: true,
            ..moderator
        };
        assert_eq!(
            acts(&timed_out)[6..],
            [Some(Timeout), Some(LiftTimeout), Some(Kick), Some(Ban)]
        );
        let in_dm = Context {
            moderate: true,
            ..cx(Surface::DmRow)
        };
        assert!(!acts(&in_dm).contains(&Some(Kick)));
    }

    /// GEL-91: a moderator who may give the member a timeout resets the
    /// nickname they have in the server; nobody resets one that is not
    /// there, and nobody without the moderation or outside the server.
    #[test]
    fn a_moderator_resets_a_nickname_the_member_has() {
        let named = Context {
            moderate: true,
            server_nickname: true,
            ..cx(Surface::MemberList)
        };
        assert_eq!(
            acts(&named)[5..],
            [
                None,
                Some(Timeout),
                Some(ResetNickname),
                Some(Kick),
                Some(Ban)
            ]
        );
        let timed_out = Context {
            timed_out: true,
            ..named
        };
        assert_eq!(
            acts(&timed_out)[6..],
            [
                Some(Timeout),
                Some(LiftTimeout),
                Some(ResetNickname),
                Some(Kick),
                Some(Ban)
            ]
        );
        for (cx, why) in [
            (
                Context {
                    server_nickname: false,
                    ..named
                },
                "no nickname",
            ),
            (
                Context {
                    moderate: false,
                    ..named
                },
                "no moderation of them",
            ),
            (Context { own: true, ..named }, "oneself"),
            (
                Context {
                    surface: Surface::DmRow,
                    ..named
                },
                "outside the server",
            ),
        ] {
            assert!(!acts(&cx).contains(&Some(ResetNickname)), "{why}");
        }
    }
}
