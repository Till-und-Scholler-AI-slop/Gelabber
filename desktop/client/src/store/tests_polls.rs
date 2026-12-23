use super::tests::{id, message};
use super::*;

/// A poll "Essen?" with two answers; `mine` as the server writes it.
fn poll(revision: i64, votes: [i64; 2], voters: i64, mine: Option<serde_json::Value>) -> Message {
    let mut poll = serde_json::json!({
        "answers": [{"text": "Pizza", "votes": votes[0]}, {"text": "Pasta", "votes": votes[1]}],
        "multiple": false, "voters": voters,
        "ends_at": "2026-12-20T12:00:00Z", "ended_at": null,
    });
    if let Some(mine) = mine {
        poll["mine"] = mine;
    }
    Message {
        content: "Essen ||wo||?".into(),
        poll: Some(serde_json::from_value(poll).unwrap()),
        ..message(1, 10, revision)
    }
}

fn event(message: &Message) -> EventFrame {
    EventFrame {
        t: EventKind::E,
        s: id(50),
        c: Some(message.channel_id),
        n: message.revision as u64,
        ep: None,
        i: Some(message.id),
        d: Some(serde_json::to_value(message).unwrap()),
        r: None,
        personal: crate::Personal::No,
    }
}

fn state(message: Message) -> State {
    let mut s = State::default();
    s.channel_mut(id(100)).loaded = true;
    s.apply_message(message);
    s
}

fn shown(s: &State) -> Poll {
    s.shown_poll(s.find_message(id(1)).unwrap()).unwrap()
}

#[test]
fn an_event_without_my_votes_keeps_the_known_ones() {
    let mut s = state(poll(1, [1, 0], 1, Some([0].into())));
    s.apply_event(&event(&poll(2, [1, 1], 2, None)));
    let held = shown(&s);
    assert_eq!((held.voters, held.mine), (2, Some(vec![0])));
    // My own vote, from another device; `[]` arrives as `{}` in an event.
    s.apply_event(&event(&poll(3, [1, 1], 2, Some([1].into()))));
    assert_eq!(shown(&s).mine, Some(vec![1]));
    s.apply_event(&event(&poll(4, [1, 0], 1, Some(serde_json::json!({})))));
    assert_eq!(shown(&s).mine, Some(vec![]));
    // A page read before that does not bring the vote back.
    s.apply_message(poll(3, [1, 1], 2, Some([1].into())));
    assert_eq!(shown(&s).mine, Some(vec![]));
}

/// A live event may come before the page that tells what I voted for, and a
/// vote the peer does not see raises no revision.
#[test]
fn my_votes_come_from_an_answer_that_is_not_newer() {
    let mut s = state(poll(2, [1, 1], 2, None));
    s.apply_message(poll(1, [1, 0], 1, Some([0].into())));
    let held = shown(&s);
    assert_eq!((held.voters, held.mine), (2, Some(vec![0])));
    s.apply_message(poll(2, [1, 2], 3, Some([1].into())));
    let held = shown(&s);
    assert_eq!((held.voters, held.mine), (3, Some(vec![1])));
}

#[test]
fn a_click_votes_moves_the_vote_and_takes_it_back() {
    let mut s = state(poll(1, [3, 1], 4, Some(serde_json::json!([]))));
    let click = |s: &mut State, answer| {
        s.toggle_vote(id(1), answer);
        let poll = shown(s);
        let votes = [poll.answers[0].votes, poll.answers[1].votes];
        (votes, poll.voters, poll.mine.unwrap())
    };
    assert_eq!(click(&mut s, 0), ([4, 1], 5, vec![0]));
    assert_eq!(click(&mut s, 1), ([3, 2], 5, vec![1]));
    assert_eq!(click(&mut s, 1), ([3, 1], 4, vec![]));
    let mut several = poll(1, [3, 1], 4, Some(serde_json::json!([])));
    several.poll.as_mut().unwrap().multiple = true;
    let mut s = state(several);
    assert_eq!(click(&mut s, 1), ([3, 2], 5, vec![1]));
    assert_eq!(click(&mut s, 0), ([4, 2], 5, vec![0, 1]));
    assert_eq!(click(&mut s, 1), ([4, 1], 5, vec![0]));
}

#[test]
fn a_reply_quotes_the_question_as_it_is_written() {
    let mut s = state(poll(1, [0, 0], 0, None));
    let mut reply = message(2, 20, 1);
    reply.reply = Some(Reply {
        id: id(1),
        deleted: false,
        author: None,
        excerpt: None,
        has_attachment: false,
        voice_ms: None,
        has_gif: false,
        has_poll: true,
        joined: false,
    });
    s.apply_message(reply);
    s.apply_event(&event(&poll(2, [1, 0], 1, None)));
    let quoted = s.find_message(id(2)).unwrap().reply.clone().unwrap();
    assert!(quoted.has_poll);
    assert_eq!(quoted.excerpt.as_deref(), Some("Essen ||wo||?"));
}

#[test]
fn a_line_names_the_winners_of_its_kind_only() {
    let line = |kind: &str, winners: serde_json::Value| SystemMessage {
        kind: kind.into(),
        params: serde_json::json!({"question": "Essen?", "winners": winners}),
    };
    let ended = line("poll_ended", ["Pizza", "Pasta"].into());
    assert_eq!(ended.poll_ended(), Some(("Essen?", vec!["Pizza", "Pasta"])));
    let nobody = line("poll_ended", serde_json::json!({}));
    assert_eq!(nobody.poll_ended(), Some(("Essen?", vec![])));
    assert_eq!(line("later", serde_json::json!([])).poll_ended(), None);
}
