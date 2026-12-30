//! What a DM's history start says under its first line (GEL-289): how the
//! user stands to the other person with the fitting buttons, since when
//! they are friends and the friendship's anniversary, and "👋 Winken" in a
//! conversation without a message.

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Utc};
use gelabber_client::{DirectMessage, FriendAction, FriendTarget, OpState, State};
use gelabber_i18n::{blocks, chat as texts, friends, intl};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::shell::overlays::{self, Question};

/// The text "👋 Winken" sends.
pub const WAVE: &str = "👋";

/// How the user stands to the other person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relation {
    /// Their account is deleted: the start says nothing more.
    Deleted,
    /// The user blocks them.
    Blocked,
    /// Friends since `since` (a local date), `years` long today when it is
    /// the friendship's anniversary.
    Friend {
        since: NaiveDate,
        years: Option<u32>,
    },
    /// Their friend request waits for the user.
    Incoming,
    /// The user's friend request waits for them.
    Outgoing,
    None,
    /// The friend list is not loaded yet.
    Unknown,
}

/// A button of a DM's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DmAction {
    AddFriend,
    Accept,
    Decline,
    Withdraw,
    /// The profile the header's peer button opens.
    Profile,
    /// `BlockButton`'s "Blockieren", asked first.
    Block,
    Unblock,
    /// Sends [`WAVE`].
    Wave,
}

impl DmAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::AddFriend => friends::card_add(),
            Self::Accept => friends::action_accept(),
            Self::Decline => friends::action_decline(),
            Self::Withdraw => friends::action_withdraw(),
            Self::Profile => texts::list_start_profile(),
            Self::Block => blocks::action_block(),
            Self::Unblock => blocks::action_unblock(),
            Self::Wave => texts::list_start_wave(),
        }
    }
}

/// What the start of a DM shows under its first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DmNote {
    pub peer: Uuid,
    pub relation: Relation,
    /// "Blockieren" is known to be right: the blocks are loaded.
    pub blocks_known: bool,
    /// "👋 Winken" shows.
    pub greet: bool,
    /// Their message request waits for an answer under the conversation:
    /// the start names them and says no more.
    pub asked: bool,
    /// The buttons whose request is on its way: shown, not pressable.
    pub busy: Vec<DmAction>,
}

impl DmNote {
    /// The start of `dm` for the signed-in user on the local day `today`,
    /// `empty` while it has no message, `waving` while a "👋" is on its
    /// way there.
    pub fn of(s: &State, dm: &DirectMessage, empty: bool, waving: bool, today: NaiveDate) -> Self {
        let peer = dm.peer.id;
        let relation = if dm.peer.deleted {
            Relation::Deleted
        } else if dm.blocked {
            Relation::Blocked
        } else {
            match &s.friends {
                None => Relation::Unknown,
                Some(list) => match list.friends.iter().find(|f| f.user.id == peer) {
                    Some(f) => Relation::Friend {
                        since: f.since.with_timezone(&Local).date_naive(),
                        years: anniversary(f.since, today, &Local),
                    },
                    None => match list.relation(peer) {
                        gelabber_client::Relation::Incoming => Relation::Incoming,
                        gelabber_client::Relation::Outgoing => Relation::Outgoing,
                        _ => Relation::None,
                    },
                },
            }
        };
        let request_full = dm.request.is_some_and(|r| r.incoming || r.remaining <= 0);
        let greet =
            empty && !request_full && !matches!(relation, Relation::Deleted | Relation::Blocked);
        let pending = |key: &str| matches!(s.op(key), Some(OpState::Pending));
        let blocking = pending(&format!("block:{peer}")) || pending(&format!("unblock:{peer}"));
        let busy = [
            (pending("friend_send"), DmAction::AddFriend),
            (pending(&FriendAction::Accept.op(peer)), DmAction::Accept),
            (pending(&FriendAction::Decline.op(peer)), DmAction::Decline),
            (
                pending(&FriendAction::Withdraw.op(peer)),
                DmAction::Withdraw,
            ),
            (blocking, DmAction::Block),
            (blocking, DmAction::Unblock),
            (waving, DmAction::Wave),
        ]
        .into_iter()
        .filter_map(|(busy, action)| busy.then_some(action))
        .collect();
        Self {
            peer,
            relation,
            blocks_known: s.blocks.is_some(),
            greet,
            asked: dm.request.is_some_and(|r| r.incoming),
            busy,
        }
    }

    /// The lines under "Anfang der Unterhaltung.", in order: the
    /// anniversary, then the relation; `name` is the other person's.
    pub fn lines(&self, name: &str) -> Vec<String> {
        if self.asked {
            return Vec::new();
        }
        match &self.relation {
            Relation::Friend { since, years } => {
                let date =
                    intl::format_date(&super::calendar::date_fields(*since), intl::DateStyle::Long);
                years
                    .map(texts::list_start_anniversary)
                    .into_iter()
                    .chain([texts::list_start_friends_since(&date)])
                    .collect()
            }
            Relation::Blocked => vec![blocks::composer_blocked(name)],
            Relation::Incoming => vec![texts::list_start_incoming(name)],
            Relation::Outgoing => vec![texts::list_start_outgoing().to_owned()],
            Relation::Deleted | Relation::None | Relation::Unknown => Vec::new(),
        }
    }

    /// The row of buttons: the relation's, then "Profil" and the block
    /// button. None for a deleted account,
    /// "Profil" alone while they ask to write.
    pub fn actions(&self) -> Vec<DmAction> {
        if self.asked {
            return vec![DmAction::Profile];
        }
        let own: &[DmAction] = match self.relation {
            Relation::Deleted => return Vec::new(),
            Relation::Incoming => &[DmAction::Accept, DmAction::Decline],
            Relation::Outgoing => &[DmAction::Withdraw],
            Relation::None => &[DmAction::AddFriend],
            Relation::Blocked | Relation::Friend { .. } | Relation::Unknown => &[],
        };
        let block = match self.relation {
            Relation::Blocked => Some(DmAction::Unblock),
            _ => self.blocks_known.then_some(DmAction::Block),
        };
        own.iter()
            .copied()
            .chain([DmAction::Profile])
            .chain(block)
            .collect()
    }

    pub fn busy(&self, action: DmAction) -> bool {
        self.busy.contains(&action)
    }
}

/// How many years a friendship begun at `since` turns on the local day
/// `today`, in the time zone `zone`; `None` on any other day and in its
/// first year. One begun on 29 February counts on 28 February in other
/// years.
pub fn anniversary<Tz: TimeZone>(since: DateTime<Utc>, today: NaiveDate, zone: &Tz) -> Option<u32> {
    let since = since.with_timezone(zone).date_naive();
    let years = u32::try_from(today.year() - since.year())
        .ok()
        .filter(|y| *y >= 1)?;
    let day = since
        .with_year(today.year())
        .or_else(|| NaiveDate::from_ymd_opt(today.year(), 2, 28))?;
    (day == today).then_some(years)
}

/// Does what `action` asks for the other person `peer`, called `name`,
/// as the profile card's friend and block buttons do. "Profil" and
/// "👋 Winken" are the conversation's to do.
pub(super) fn run(ctx: &egui::Context, app: &AppCtx, peer: Uuid, name: &str, action: DmAction) {
    match action {
        DmAction::AddFriend => app.client.send_friend_request(FriendTarget::User(peer)),
        DmAction::Accept => app.client.friend_action(FriendAction::Accept, peer),
        DmAction::Decline => app.client.friend_action(FriendAction::Decline, peer),
        DmAction::Withdraw => app.client.friend_action(FriendAction::Withdraw, peer),
        DmAction::Block => overlays::ask(ctx, Question::block(peer, name)),
        DmAction::Unblock => app.client.unblock_user(peer),
        DmAction::Profile | DmAction::Wave => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn years(since: &str, today: NaiveDate) -> Option<u32> {
        anniversary(at(since), today, &Utc)
    }

    #[test]
    fn the_day_itself_counts_the_years() {
        assert_eq!(years("2025-12-21T15:00:00Z", day(2026, 12, 21)), Some(1));
        assert_eq!(years("2023-12-21T15:00:00Z", day(2026, 12, 21)), Some(3));
        assert_eq!(years("2025-12-21T15:00:00Z", day(2026, 12, 20)), None);
        assert_eq!(years("2025-12-21T15:00:00Z", day(2026, 12, 22)), None);
    }

    #[test]
    fn the_first_year_has_none() {
        assert_eq!(years("2026-12-21T08:00:00Z", day(2026, 12, 21)), None);
        assert_eq!(years("2026-01-05T08:00:00Z", day(2026, 12, 21)), None);
        // A friendship from the future (a clock off) has none either.
        assert_eq!(years("2027-12-21T08:00:00Z", day(2026, 12, 21)), None);
    }

    #[test]
    fn the_29th_of_february_counts_on_the_28th_in_other_years() {
        let leap = "2024-02-29T12:00:00Z";
        assert_eq!(years(leap, day(2025, 2, 28)), Some(1));
        assert_eq!(years(leap, day(2025, 3, 1)), None);
        assert_eq!(years(leap, day(2028, 2, 29)), Some(4));
        assert_eq!(
            years(leap, day(2028, 2, 28)),
            None,
            "the day itself is there"
        );
        // Begun on the 28th, it stays on the 28th.
        assert_eq!(years("2024-02-28T12:00:00Z", day(2028, 2, 28)), Some(4));
        assert_eq!(years("2024-02-28T12:00:00Z", day(2028, 2, 29)), None);
    }

    #[test]
    fn the_day_is_the_local_one() {
        // 23:30 UTC on 21 December is already the 22nd an hour east, and
        // still the 21st an hour west.
        let since = at("2025-12-21T23:30:00Z");
        let east = FixedOffset::east_opt(3600).unwrap();
        let west = FixedOffset::west_opt(3600).unwrap();
        assert_eq!(anniversary(since, day(2026, 12, 22), &east), Some(1));
        assert_eq!(anniversary(since, day(2026, 12, 21), &east), None);
        assert_eq!(anniversary(since, day(2026, 12, 21), &west), Some(1));
    }

    /// The DM with Jonas, with the fields of `more`.
    fn dm(more: serde_json::Value) -> DirectMessage {
        let mut dm = serde_json::json!({
            "id": Uuid::from_u128(0xd1), "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": Uuid::from_u128(0x7c), "name": "Jonas", "avatar_url": null}
        });
        if let (Some(dm), Some(more)) = (dm.as_object_mut(), more.as_object()) {
            dm.extend(more.clone());
        }
        serde_json::from_value(dm).unwrap()
    }

    #[test]
    fn wave_is_offered_while_empty_where_the_user_may_write() {
        use serde_json::json;
        let s = State::default();
        let today = day(2026, 12, 21);
        let greet = |dm: &DirectMessage, empty| DmNote::of(&s, dm, empty, false, today).greet;
        assert!(greet(&dm(json!({})), true));
        assert!(!greet(&dm(json!({})), false), "a message is there");
        assert!(greet(
            &dm(json!({"request": {"incoming": false, "remaining": 1}})),
            true
        ));
        let not_writable = [
            json!({"request": {"incoming": true}}),
            json!({"request": {"incoming": false, "remaining": 0}}),
            json!({"blocked": true}),
            json!({"peer": {"id": Uuid::from_u128(0x7c), "name": "", "avatar_url": null, "deleted": true}}),
        ];
        for more in not_writable {
            assert!(!greet(&dm(more.clone()), true), "{more}");
        }
        // While its "👋" is on the way, the button takes no second click.
        let waving = DmNote::of(&s, &dm(json!({})), true, true, today);
        assert!(waving.greet && waving.busy(DmAction::Wave));
        assert!(!DmNote::of(&s, &dm(json!({})), true, false, today).busy(DmAction::Wave));
    }

    #[test]
    fn the_relation_comes_from_the_friend_list() {
        use serde_json::json;
        let jonas = json!({"id": Uuid::from_u128(0x7c), "name": "Jonas", "username": "jonas"});
        let today = day(2026, 12, 21);
        let of = |list: Option<serde_json::Value>| {
            let mut s = State::default();
            s.friends = list.map(|l| serde_json::from_value(l).unwrap());
            DmNote::of(&s, &dm(json!({})), false, false, today).relation
        };
        assert_eq!(of(None), Relation::Unknown);
        assert_eq!(of(Some(json!({}))), Relation::None);
        let request = json!([{"user": jonas, "created_at": "2026-12-01T00:00:00Z"}]);
        assert_eq!(of(Some(json!({"incoming": request}))), Relation::Incoming);
        assert_eq!(of(Some(json!({"outgoing": request}))), Relation::Outgoing);
        let since = Local
            .with_ymd_and_hms(2024, 12, 21, 12, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            of(Some(json!({"friends": [{"user": jonas, "since": since}]}))),
            Relation::Friend {
                since: day(2024, 12, 21),
                years: Some(2)
            }
        );
    }

    fn note(relation: Relation) -> DmNote {
        DmNote {
            peer: Uuid::from_u128(0x7c),
            relation,
            blocks_known: true,
            greet: false,
            asked: false,
            busy: Vec::new(),
        }
    }

    #[test]
    fn each_relation_says_its_line_and_offers_its_buttons() {
        use DmAction::*;
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let friend = note(Relation::Friend {
            since: day(2025, 12, 21),
            years: None,
        });
        assert_eq!(
            friend.lines("Jonas"),
            ["Ihr seid seit 21. Dezember 2025 befreundet."]
        );
        assert_eq!(friend.actions(), [Profile, Block]);
        let party = note(Relation::Friend {
            since: day(2023, 12, 21),
            years: Some(3),
        });
        assert_eq!(
            party.lines("Jonas"),
            [
                "Heute vor 3 Jahren habt ihr euch angefreundet.",
                "Ihr seid seit 21. Dezember 2023 befreundet."
            ]
        );
        let one = note(Relation::Friend {
            since: day(2025, 12, 21),
            years: Some(1),
        });
        assert_eq!(
            one.lines("Jonas")[0],
            "Heute vor einem Jahr habt ihr euch angefreundet."
        );
        let incoming = note(Relation::Incoming);
        assert_eq!(
            incoming.lines("Jonas"),
            ["Jonas möchte mit dir befreundet sein."]
        );
        assert_eq!(incoming.actions(), [Accept, Decline, Profile, Block]);
        let outgoing = note(Relation::Outgoing);
        assert_eq!(outgoing.lines("Jonas"), ["Anfrage gesendet."]);
        assert_eq!(outgoing.actions(), [Withdraw, Profile, Block]);
        let none = note(Relation::None);
        assert!(none.lines("Jonas").is_empty());
        assert_eq!(none.actions(), [AddFriend, Profile, Block]);
        let blocked = note(Relation::Blocked);
        assert_eq!(blocked.lines("Jonas"), ["Du hast Jonas blockiert."]);
        assert_eq!(blocked.actions(), [Profile, Unblock]);
        let unknown = note(Relation::Unknown);
        assert!(unknown.lines("Jonas").is_empty());
        assert_eq!(unknown.actions(), [Profile, Block]);
        let deleted = note(Relation::Deleted);
        assert!(deleted.lines("Jonas").is_empty());
        assert!(deleted.actions().is_empty());
        // A message request's bar answers it; the note only shows who asks.
        let mut asked = note(Relation::Incoming);
        asked.asked = true;
        assert_eq!(asked.actions(), [Profile]);
        // Without the blocks, no "Blockieren" (`BlockButton`).
        let mut blind = note(Relation::None);
        blind.blocks_known = false;
        assert_eq!(blind.actions(), [AddFriend, Profile]);
    }
}
