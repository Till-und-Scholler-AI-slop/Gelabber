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
    super::actions::note_reaction(&ctx, me, "👍", true);
    super::actions::note_reaction(&ctx, me, "🎉", false);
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
fn the_gif_status_and_the_limits_are_asked_per_account_and_again_after_a_failure() {
    let t0 = std::time::Instant::now();
    let mut asked = None;
    assert!(ask_again(&mut asked, 1, true, false, t0));
    // Asked: not again while it runs or once it is in.
    assert!(!ask_again(&mut asked, 1, true, false, t0));
    assert!(!ask_again(&mut asked, 1, false, false, t0));
    // Signed out and in: the status was dropped, it is asked again.
    assert!(ask_again(&mut asked, 2, true, false, t0));
    // A failed ask waits, then goes again.
    assert!(!ask_again(&mut asked, 2, false, true, t0));
    assert!(!ask_again(&mut asked, 2, false, true, t0 + ASK_RETRY / 2));
    assert!(ask_again(&mut asked, 2, false, true, t0 + ASK_RETRY));
    assert!(!ask_again(&mut asked, 2, false, true, t0 + ASK_RETRY));
}

#[test]
fn another_account_gets_none_of_the_chat_state() {
    let ctx = egui::Context::default();
    let (a, b, channel) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    switch_account(&ctx, a);
    let secret = Unsent {
        text: "Geheim".into(),
        reply: None,
    };
    restore_drafts(&ctx, HashMap::from([(channel, secret.clone())]));
    let mut looked = lookup::Lookup::open(lookup::Tab::All, true);
    looked.search.text = "Urlaub".into();
    chat_state(&ctx).lock().lookups.insert(channel, looked);
    // The same account again keeps it.
    switch_account(&ctx, a);
    assert_eq!(drafts(&ctx).get(&channel), Some(&secret));
    switch_account(&ctx, b);
    assert!(drafts(&ctx).is_empty());
    assert!(with_drafts(&ctx).is_empty());
    assert!(chat_state(&ctx).lock().lookups.is_empty());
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
