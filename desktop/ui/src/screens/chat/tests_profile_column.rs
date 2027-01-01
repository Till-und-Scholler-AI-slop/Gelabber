//! The profile column beside a DM (GEL-324): the header's "Profilspalte"
//! shows the peer's profile where a server has its member list, kept for
//! every DM; a window without room for it shows it in the page's place for
//! now, and the avatar opens the person's card.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use egui::accesskit::{Role, Toggled};
use egui::{Key, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, Reply, click_role, focused_label, launcher, wait_for, wait_for_label,
    wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::shell::overlays::person_card::testing::{entries, more};
use crate::setup::Launcher;

type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const KAI: &str = "00000000-0000-4000-8000-00000000007e";
const WITH_MIA: &str = "00000000-0000-4000-8000-0000000000d9";
const WITH_KAI: &str = "00000000-0000-4000-8000-0000000000da";
const TOGGLE: &str = "Profilspalte";

fn dm(channel: &str, peer: &str, name: &str, deleted: bool) -> Value {
    json!({
        "id": channel, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
        "peer": {"id": peer, "name": name, "avatar_url": null, "deleted": deleted},
    })
}

fn profile(id: &str, name: &str) -> Value {
    json!({
        "id": id, "name": name, "username": name.to_lowercase(), "deactivated": false,
        "avatar_url": null, "created_at": "2025-03-04T12:00:00Z", "bio": null,
        "pronouns": null, "status_text": null, "accent_color": null, "banner_color": null,
        "banner_url": null, "avatar_decoration": null,
        "can_message": true, "can_friend": true, "operator": false, "mutual_servers": {"items": [], "more": 0},
        "mutual_friends": {"items": [], "more": 0}
    })
}

/// DMs with Mia and Kai, one message in each. Mia's profile fails while
/// `failing` holds; `gone`: Mia deleted her account.
fn api(failing: Arc<AtomicBool>, gone: bool) -> FakeApi {
    FakeApi::start(true, routes(failing, gone))
}

fn routes(
    failing: Arc<AtomicBool>,
    gone: bool,
) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
    let dms = json!([
        dm(WITH_MIA, MIA, "Mia", gone),
        dm(WITH_KAI, KAI, "Kai", false)
    ]);
    move |method, path, _| {
        let reply = match path {
            "/dms" => json!(dms),
            "/users/me/blocks" => json!([]),
            "/friends" => json!({"friends": [], "incoming": [], "outgoing": []}),
            "/me/nicknames" => json!([]),
            _ if path == format!("/dms/{WITH_MIA}") => dms[0].clone(),
            _ if path == format!("/dms/{WITH_KAI}") => dms[1].clone(),
            _ if path == format!("/users/{MIA}") => {
                if failing.load(Ordering::SeqCst) {
                    return Some(Reply::error(500, "internal"));
                }
                profile(MIA, "Mia")
            }
            _ if path == format!("/users/{KAI}") => {
                let mut kai = profile(KAI, "Kai");
                kai["friends_since"] = json!("2026-11-05T12:00:00Z");
                kai["mutual_servers"] = json!({"items": [{"id": HOME, "name": "Brettspiele", "icon_url": null}],
                           "more": 0});
                kai["mutual_friends"] = json!({"items": [{"id": MIA, "name": "Mia",
                    "username": "mia", "avatar_url": null}], "more": 0});
                kai
            }
            _ => {
                let of = path.strip_prefix("/channels/");
                match of.and_then(|rest| rest.split_once('/')) {
                    Some((channel, "read")) => json!({
                        "channel_id": channel, "server_id": null, "read_message_id": null,
                        "read_at": null, "read_order": null,
                        "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                        "suppress_everyone": false, "content_hidden": false, "unread_count": 0, "mention_count": 0,
                    }),
                    Some((_, "pins")) => json!({"unseen": false, "pins": []}),
                    Some((channel, "messages")) => json!({"messages": [{
                    "id": "00000000-0000-4000-8000-000000000101", "channel_id": channel,
                    "author": {"id": MIA, "name": "Mia", "avatar_url": null},
                    "content": "Hallo", "attachments": [],
                    "created_at": "2026-11-05T16:01:00Z", "edited_at": null,
                    "revision": 0, "created_order": 1,
                    }], "has_more": false}),
                    _ => return workspace(method, path),
                }
            }
        };
        Some(Reply::json(reply))
    }
}

fn open(api: &FakeApi, channel: &str) -> Harness<'static> {
    let mut harness = launcher(api, &format!("/d/{channel}"));
    wait_for_label(&mut harness, "Hallo");
    wait_until_idle(&mut harness);
    harness
}

/// The toggle's pressed state, or `None` without one.
fn toggle(h: &Harness<'_>) -> Option<bool> {
    let node = h.query_by_role_and_label(Role::Button, TOGGLE)?;
    Some(node.accesskit_node().toggled() == Some(Toggled::True))
}

/// The column's heading, where one shows.
fn column(h: &Harness<'_>) -> Option<egui::Rect> {
    h.query_by_role_and_label(Role::Heading, "Profil")
        .map(|n| n.rect())
}

/// What the platform keeps for the next start.
fn stored(h: &Harness<'_>) -> Value {
    serde_json::to_value(crate::screens::layout::sidebars(&h.ctx)).expect("json")
}

/// Whether the card of `name` shows.
fn card(h: &Harness<'_>, name: &str) -> bool {
    h.query_by_role_and_label(Role::Heading, &format!("Profil von {name}"))
        .is_some()
}

/// "Profilspalte" opens Mia's profile beside the messages, where a server's
/// member list sits, and keeps the choice: Kai's DM opens with his, until
/// the toggle closes it.
#[test]
fn the_profile_column_opens_beside_the_messages_and_is_kept() {
    let _config = TempConfig::new("dm-profile-column");
    let api = api(Arc::default(), false);
    let mut harness = open(&api, WITH_MIA);
    assert_eq!(toggle(&harness), Some(false));
    assert!(column(&harness).is_none());
    assert!(!api.saw(&format!("GET /users/{MIA}")));

    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for(&mut harness, "Mia's username", |h| {
        h.query_by_label("@mia").is_some()
    });
    // It slides in.
    wait_until_idle(&mut harness);
    assert_eq!(toggle(&harness), Some(true));
    assert_eq!(stored(&harness)["dm_profile"], json!(true));
    let heading = column(&harness).expect("the column");
    let message = harness.get_by_label("Hallo").rect();
    assert!(heading.left() > message.right(), "{heading:?} {message:?}");
    assert!(heading.left() >= 1280.0 - 248.0 - 1.0, "{heading:?}");
    // No "Schließen": the toggle closes it.
    let close = harness.query_by_role_and_label(Role::Button, "Schließen");
    assert!(close.is_none());
    more(&mut harness);
    let offered = entries(&harness);
    for action in ["Freund hinzufügen", "Blockieren", "Melden"] {
        assert!(offered.iter().any(|e| e == action), "{offered:?}");
    }
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| entries(h).is_empty());

    click_role(&mut harness, Role::Link, "Kai");
    wait_for(&mut harness, "Kai's username", |h| {
        h.query_by_label("@kai").is_some()
    });
    assert_eq!(toggle(&harness), Some(true));

    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for(&mut harness, "no column", |h| column(h).is_none());
    assert_eq!(toggle(&harness), Some(false));
    assert_eq!(stored(&harness).get("dm_profile"), None);
}

/// GEL-210: the member list's key toggles the profile in a DM.
#[test]
fn the_member_lists_key_toggles_the_profile_column() {
    use crate::screens::shell::overlays::shortcut_sheet::{Row, press};
    let _config = TempConfig::new("dm-profile-column-key");
    let api = api(Arc::default(), false);
    let mut harness = open(&api, WITH_MIA);
    press(&mut harness, Row::MemberList, 0);
    wait_for(&mut harness, "the column", |h| column(h).is_some());
    press(&mut harness, Row::MemberList, 0);
    wait_for(&mut harness, "no column", |h| column(h).is_none());
}

/// With the column open the avatar takes the focus into it instead of
/// opening the card: the next Tab reaches the column's first control.
#[test]
fn the_avatar_moves_the_focus_into_the_open_column() {
    let _config = TempConfig::new("dm-profile-column-avatar");
    let api = api(Arc::default(), false);
    let mut harness = open(&api, WITH_MIA);
    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for(&mut harness, "Mia's username", |h| {
        h.query_by_label("@mia").is_some()
    });
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Offline Mia");
    wait_until_idle(&mut harness);
    assert!(!card(&harness, "Mia"));
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert_eq!(
        focused_label(&harness).as_deref(),
        Some("Benutzernamen kopieren")
    );
}

#[test]
fn shared_friends_and_servers_open_from_the_profile() {
    let _config = TempConfig::new("dm-profile-shared");
    let api = api(Arc::default(), false);
    let mut harness = open(&api, WITH_KAI);
    let shares = |h: &Harness<'_>| {
        ["Konto erstellt", "Befreundet seit"]
            .iter()
            .all(|label| h.query_by_role_and_label(Role::Label, label).is_some())
            && h.query_by_role_and_label(Role::Heading, "Gemeinsame Server")
                .is_some()
            && h.query_by_role_and_label(Role::Heading, "Gemeinsame Freunde")
                .is_some()
    };
    click_role(&mut harness, Role::Button, "Offline Kai");
    wait_for(&mut harness, "Kai's card", |h| card(h, "Kai"));
    wait_until_idle(&mut harness);
    // The card is short: what they share is in the whole profile.
    assert!(!shares(&harness));
    click_role(&mut harness, Role::Button, "Ganzes Profil");
    wait_for(&mut harness, "what Kai shares, in the column", |h| {
        column(h).is_some() && shares(h)
    });
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Mia");
    wait_for(&mut harness, "Mia's card", |h| card(h, "Mia"));
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the card to close", |h| !card(h, "Mia"));
    assert!(column(&harness).is_some());
    click_role(&mut harness, Role::Link, "Brettspiele");
    wait_for_path(&mut harness, &format!("/s/{HOME}"));
}

/// Kai's profile stays open, from his card and from the toggle: a new status
/// (`pf`) shows with the rest of it still there; once he shows his card only
/// to friends, the rest goes without opening it again; when it cannot be
/// read again, it goes too.
#[test]
fn an_open_profile_follows_its_owners_changes() {
    for from_card in [true, false] {
        let _config = TempConfig::new("dm-profile-live");
        // What Kai's profile answers: 0 whole, 1 limited, 2 an error.
        let kai = Arc::new(AtomicU8::new(0));
        let answers = kai.clone();
        let read = Arc::new(AtomicUsize::new(0));
        let counted = read.clone();
        let base = routes(Arc::default(), false);
        let api = FakeApi::with_gateway(true, move |method, path, body| {
            let mut reply = base(method, path, body)?;
            if path == format!("/users/{KAI}") {
                counted.fetch_add(1, Ordering::SeqCst);
                match answers.load(Ordering::SeqCst) {
                    0 => reply.body["bio"] = json!("Spielt Go."),
                    1 => reply = Reply::json(profile(KAI, "Kai")),
                    _ => return Some(Reply::error(500, "internal")),
                }
            }
            Some(reply)
        });
        let status = |text: Option<&str>| {
            api.gateway.push(json!({"op": "pf", "p": {
                "user_id": KAI, "name": "Kai", "username": "kai", "avatar_url": null,
                "status_text": text, "status_emoji": null, "accent_color": null,
                "avatar_decoration": null,
            }}));
        };
        let reads = || read.load(Ordering::SeqCst);
        let whole = |h: &Harness<'_>| {
            h.query_by_label("Spielt Go.").is_some()
                && h.query_by_role_and_label(Role::Heading, "Gemeinsame Server")
                    .is_some()
        };
        let mut harness = open(&api, WITH_KAI);
        if from_card {
            click_role(&mut harness, Role::Button, "Offline Kai");
            wait_for(&mut harness, "Kai's card", |h| card(h, "Kai"));
            wait_until_idle(&mut harness);
            click_role(&mut harness, Role::Button, "Ganzes Profil");
        } else {
            click_role(&mut harness, Role::Button, TOGGLE);
        }
        wait_for(&mut harness, "Kai's whole profile", whole);
        wait_until_idle(&mut harness);

        let before = reads();
        status(Some("Beim Turnier"));
        wait_for(&mut harness, "the new status, read again", |h| {
            assert!(whole(h), "the profile blinked");
            h.query_all_by_label("Beim Turnier").next().is_some() && reads() > before
        });
        wait_until_idle(&mut harness);
        assert!(whole(&harness));

        kai.store(1, Ordering::SeqCst);
        status(None);
        wait_for(&mut harness, "the limited card", |h| {
            h.query_by_label("Spielt Go.").is_none()
        });
        wait_until_idle(&mut harness);
        assert!(harness.query_by_label("@kai").is_some());
        assert!(!whole(&harness));

        kai.store(0, Ordering::SeqCst);
        status(None);
        wait_for(&mut harness, "the whole profile again", whole);
        wait_until_idle(&mut harness);
        kai.store(2, Ordering::SeqCst);
        status(None);
        wait_for_label(&mut harness, "Erneut versuchen");
        assert!(!whole(&harness));
    }
}

/// A deleted account has no profile to show: no toggle, and no column
/// though it was left open.
#[test]
fn a_deleted_peer_has_no_profile_column() {
    let _config = TempConfig::new("dm-profile-column-deleted");
    let api = api(Arc::default(), true);
    let mut harness = open(&api, WITH_KAI);
    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for(&mut harness, "the column", |h| column(h).is_some());
    click_role(&mut harness, Role::Link, "Gelöschtes Konto");
    wait_for_label(&mut harness, "Hallo");
    wait_until_idle(&mut harness);
    assert_eq!(toggle(&harness), None);
    assert!(column(&harness).is_none());
}

/// Between 801 and 1130 the toggle shows the profile beside the page for
/// now only; up to 800 the toggle and the avatar's card lead to the profile
/// in the page's place, with the way back.
#[test]
fn a_narrower_window_keeps_nothing_and_a_small_one_shows_it_in_the_pages_place() {
    let _config = TempConfig::new("dm-profile-column-narrow");
    let api = api(Arc::default(), false);
    let mut harness = open(&api, WITH_MIA);
    harness.set_size(vec2(1000.0, 800.0));
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for(&mut harness, "the column", |h| column(h).is_some());
    assert_eq!(toggle(&harness), Some(true));
    assert_eq!(stored(&harness).get("dm_profile"), None);
    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for(&mut harness, "no column", |h| column(h).is_none());

    harness.set_size(vec2(780.0, 800.0));
    wait_until_idle(&mut harness);
    assert_eq!(toggle(&harness), Some(false));
    for (by_toggle, close) in [(false, "Zurück"), (false, "Esc"), (true, "Zurück")] {
        if by_toggle {
            click_role(&mut harness, Role::Button, TOGGLE);
        } else {
            click_role(&mut harness, Role::Button, "Offline Mia");
            wait_for(&mut harness, "the card", |h| card(h, "Mia"));
            wait_until_idle(&mut harness);
            click_role(&mut harness, Role::Button, "Ganzes Profil");
        }
        wait_for(&mut harness, "the view", |h| {
            column(h).is_some() && h.query_by_label("Hallo").is_none()
        });
        wait_until_idle(&mut harness);
        if close == "Esc" {
            harness.key_press(Key::Escape);
        } else {
            click_role(&mut harness, Role::Button, close);
        }
        wait_for(&mut harness, "the page", |h| {
            column(h).is_none() && h.query_by_label("Hallo").is_some()
        });
        wait_until_idle(&mut harness);
    }
}

/// A profile that failed to load shows what the DM knows and "Erneut
/// versuchen", which asks again; the card shows what it knows.
#[test]
fn a_failed_profile_offers_to_try_again() {
    let _config = TempConfig::new("dm-profile-column-retry");
    let failing = Arc::new(AtomicBool::new(true));
    let api = api(failing.clone(), false);
    let mut harness = open(&api, WITH_MIA);
    click_role(&mut harness, Role::Button, "Offline Mia");
    wait_for(&mut harness, "the card", |h| card(h, "Mia"));
    more(&mut harness);
    assert!(entries(&harness).iter().any(|e| e == "Melden"));
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| entries(h).is_empty());
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "no card", |h| !card(h, "Mia"));

    click_role(&mut harness, Role::Button, TOGGLE);
    wait_for_label(&mut harness, "Erneut versuchen");
    assert!(harness.query_by_label("@mia").is_none());
    failing.store(false, Ordering::SeqCst);
    click_role(&mut harness, Role::Button, "Erneut versuchen");
    wait_for(&mut harness, "Mia's username", |h| {
        h.query_by_label("@mia").is_some()
    });
    assert!(harness.query_by_label("Erneut versuchen").is_none());
}
