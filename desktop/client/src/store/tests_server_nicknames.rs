//! Nicknames (GEL-91) and pictures (GEL-94) per server: who is shown how
//! inside a server, and the member event that changes it live.

use std::collections::HashMap;
use std::time::Instant;

use super::tests::{id, server_event, workspace};
use super::*;

/// The member event of the workspace's server for `user`, with `extra`
/// beside the profile.
fn member_event(user: Uuid, name: &str, extra: serde_json::Value) -> EventFrame {
    let mut d = serde_json::json!({"k": "m", "profile": {
        "user_id": user, "name": name, "username": name.to_lowercase(),
        "avatar_url": null, "status_text": null, "accent_color": null,
        "avatar_decoration": null}});
    for (key, value) in extra.as_object().into_iter().flatten() {
        d[key] = value.clone();
    }
    server_event(EventKind::E, Some(user), d)
}

fn nickname_in(s: &State, user: Uuid) -> Option<&str> {
    let detail = &s.server_details[&id(1)];
    let member = detail.members.iter().find(|m| m.user_id == user)?;
    member.nickname.as_deref()
}

/// Inside the server the viewer's own nickname for someone comes first,
/// then theirs there, then the account's name; outside it and for someone
/// not (or no longer) a member, the server's nickname plays no part.
#[test]
fn a_person_shows_by_the_viewers_nickname_then_theirs_there_then_the_account() {
    let mut s = workspace();
    let (server, jonas, kai) = (Some(id(1)), id(1), id(3));
    s.set_server_nickname(id(1), jonas, Some("Jo".into()));
    let shown = |s: &State, place, user, name| s.shown(place, user, name, None).name.to_owned();

    assert_eq!(shown(&s, server, jonas, "Jonas"), "Jo");
    assert_eq!(shown(&s, server, kai, "Kai"), "Kai");
    assert_eq!(shown(&s, None, jonas, "Jonas"), "Jonas");
    assert_eq!(shown(&s, Some(id(2)), jonas, "Jonas"), "Jonas");
    // Someone who left: the name the message carries.
    assert_eq!(shown(&s, server, id(7), "Mia"), "Mia");
    let row = &s.server_details[&id(1)].members[0];
    assert_eq!(s.shown_member(row).name, "Jo");

    s.nicknames = Some(HashMap::from([(jonas, "Jonny".to_owned())]));
    assert_eq!(shown(&s, server, jonas, "Jonas"), "Jonny");
    assert_eq!(shown(&s, None, jonas, "Jonas"), "Jonny");
    let row = &s.server_details[&id(1)].members[0];
    assert_eq!(s.shown_member(row).name, "Jonny");
    // The account's own name and picture stay what the caller holds.
    assert_eq!(row.name, "Jonas");
    let picture = s.shown(server, kai, "Kai", Some("/a/kai.png"));
    assert_eq!(picture.avatar_url, Some("/a/kai.png"));
}

/// GEL-94: inside the server the picture there comes first; outside it, in
/// another server, for someone without one and for someone who left, the
/// account's as the caller holds it.
#[test]
fn a_person_shows_the_picture_they_have_in_the_server() {
    let mut s = workspace();
    let (jonas, kai) = (id(1), id(3));
    let there = "/api/server-avatars/1/1/1";
    s.set_server_look(id(1), jonas, None, Some(there.into()));
    let picture = |place, user| {
        s.shown(place, user, "Jonas", Some("/a/jonas.png"))
            .avatar_url
    };

    assert_eq!(picture(Some(id(1)), jonas), Some(there));
    assert_eq!(picture(None, jonas), Some("/a/jonas.png"));
    assert_eq!(picture(Some(id(2)), jonas), Some("/a/jonas.png"));
    assert_eq!(picture(Some(id(1)), kai), Some("/a/jonas.png"));
    assert_eq!(picture(Some(id(1)), id(7)), Some("/a/jonas.png"));
    let row = &s.server_details[&id(1)].members[0];
    assert_eq!(s.shown_member(row).avatar_url, Some(there));
}

/// GEL-94: the member event also names the picture in its server, and a
/// profile change of the account leaves it as the event says it is.
#[test]
fn the_member_event_sets_and_clears_the_picture_live() {
    let mut s = workspace();
    let jonas = id(1);
    let shown = |s: &State| {
        let row = &s.server_details[&id(1)].members[0];
        s.shown_member(row).avatar_url.map(str::to_owned)
    };
    s.apply_event(&member_event(
        jonas,
        "Jonas",
        serde_json::json!({"nickname": "Jo", "server_avatar_url": "/s/jo"}),
    ));
    assert_eq!(shown(&s).as_deref(), Some("/s/jo"));
    assert_eq!(nickname_in(&s, jonas), Some("Jo"));
    s.apply_event(&member_event(
        jonas,
        "Jonas",
        serde_json::json!({"nickname": "Jo", "server_avatar_url": null}),
    ));
    assert_eq!(shown(&s), None);
}

/// The member list is by the name each is shown with.
#[test]
fn the_member_list_is_sorted_by_the_shown_name() {
    let mut s = workspace();
    let names = |s: &State| -> Vec<String> {
        s.member_groups(id(1))
            .iter()
            .flat_map(|g| {
                g.members
                    .iter()
                    .map(|(m, _)| s.shown_member(m).name.to_owned())
            })
            .collect()
    };
    assert_eq!(names(&s), ["Jonas", "Kai", "Lena"]);
    s.set_server_nickname(id(1), id(3), Some("Anton".into()));
    assert_eq!(names(&s), ["Anton", "Jonas", "Lena"]);
    s.nicknames = Some(HashMap::from([(id(5), "Zora".to_owned())]));
    assert_eq!(names(&s), ["Anton", "Jonas", "Zora"]);
}

/// `k: "m"` names the member's nickname in its server: it shows at once,
/// one without the field (a v0.28 server) or with `null` clears it, and
/// roles and other servers stay as they were.
#[test]
fn the_member_event_sets_and_clears_the_nickname_live() {
    let mut s = workspace();
    let jonas = id(1);
    s.server_details.get_mut(&id(1)).unwrap().members[0].role_ids = vec![id(50)];
    let mut other = s.server_details[&id(1)].clone();
    other.server.id = id(2);
    other.members[0].nickname = Some("Jojo".into());
    s.server_details.insert(id(2), other);

    s.apply_event(&member_event(
        jonas,
        "Jonas",
        serde_json::json!({"nickname": "Jo"}),
    ));
    assert_eq!(nickname_in(&s, jonas), Some("Jo"));
    assert_eq!(s.server_details[&id(1)].members[0].role_ids, [id(50)]);
    assert_eq!(
        s.server_details[&id(2)].members[0].nickname.as_deref(),
        Some("Jojo")
    );

    s.apply_event(&member_event(
        jonas,
        "Jonas",
        serde_json::json!({"nickname": null}),
    ));
    assert_eq!(nickname_in(&s, jonas), None);
    s.apply_event(&member_event(
        jonas,
        "Jonas",
        serde_json::json!({"nickname": "Jo"}),
    ));
    s.apply_event(&member_event(jonas, "Jonas B.", serde_json::json!({})));
    assert_eq!(nickname_in(&s, jonas), None);
    assert_eq!(s.server_details[&id(1)].members[0].name, "Jonas B.");
}

/// Who types in a server channel reads as they are shown there.
#[test]
fn typing_in_a_server_names_the_nickname_there() {
    let mut s = workspace();
    let now = Instant::now();
    s.apply_typing(id(100), id(3), Some(TypingStyle::Dots), now);
    assert_eq!(s.typing_text(id(100), now), "Kai tippt…");
    s.set_server_nickname(id(1), id(3), Some("Kaiser".into()));
    assert_eq!(s.typing_text(id(100), now), "Kaiser tippt…");
}
