//! What "s/old/new" and "+👍" in the composer do to the conversation's
//! messages (GEL-340; components/useTextCommands.ts). Turned down, the draft
//! stays and a toast says why.

use gelabber_client::{ChannelMessages, Client, FileEdit, Message, State, same_reaction};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::mentions::Member;
use super::pane::PaneState;
use super::{Conversation, actions, commands, composer, mentions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    NoOwn,
    NoMatch,
    Empty,
    /// `validate_content`'s code.
    Invalid(&'static str),
    Unsent,
    NoMessage,
    NoReactions,
}

impl Refusal {
    pub fn text(self) -> String {
        match self {
            Self::NoOwn => texts::text_command_no_own().to_owned(),
            Self::NoMatch => texts::text_command_no_match().to_owned(),
            Self::Empty => texts::text_command_empty().to_owned(),
            Self::Invalid(code) => crate::rules::field_message("content", code),
            Self::Unsent => texts::text_command_unsent().to_owned(),
            Self::NoMessage => texts::text_command_no_message().to_owned(),
            Self::NoReactions => texts::text_command_no_reactions().to_owned(),
        }
    }
}

/// Puts `by` in the place of the first `find` in my last message with text,
/// whose id it returns.
pub(super) fn replace(
    client: &Client,
    pane: &mut PaneState,
    conv: &Conversation,
    me: Uuid,
    find: &str,
    by: &str,
) -> Result<Uuid, Refusal> {
    // An edit on its way is what the message says next.
    let saving = pane.saving.as_ref().map(|s| (s.id, &*s.wire));
    let (id, content) = client.with_state(|s| {
        let history = s.messages(conv.channel).ok_or(Refusal::NoOwn)?;
        replaced(history, saving, me, &conv.members, find, by)
    })?;
    if let Some(content) = content {
        let draft = mentions::from_wire(&content, &conv.members);
        let picked = mentions::names_in(&content, &conv.members);
        actions::save_edit(
            client,
            pane,
            id,
            draft,
            picked,
            FileEdit::default(),
            content,
        );
    }
    Ok(id)
}

/// My last message and its new text, if that differs.
fn replaced(
    history: &ChannelMessages,
    saving: Option<(Uuid, &str)>,
    me: Uuid,
    members: &[Member],
    find: &str,
    by: &str,
) -> Result<(Uuid, Option<String>), Refusal> {
    // What still waits to go out is newer than all that was sent.
    if history.pending.iter().any(|p| p.text_editable()) {
        return Err(Refusal::Unsent);
    }
    let mut mine = history.messages.iter().rev();
    let message = mine
        .find(|m| m.author.id == me && m.text_editable())
        .ok_or(Refusal::NoOwn)?;
    let now = match saving {
        Some((id, wire)) if id == message.id => wire,
        _ => &message.content,
    };
    let content = commands::replace_first(&mentions::emoji_of_today(now, members), find, by)
        .ok_or(Refusal::NoMatch)?;
    let content = content.trim().to_owned();
    let bare = message.attachments.is_empty() && message.gif.is_none();
    match composer::validate_content(&content) {
        Some("required") if bare => Err(Refusal::Empty),
        Some("required") | None => Ok((message.id, (content != now).then_some(content))),
        Some(code) => Err(Refusal::Invalid(code)),
    }
}

/// Puts `emoji` on the newest message of the list.
pub(super) fn react(
    ctx: &egui::Context,
    client: &Client,
    pane: &mut PaneState,
    conv: &Conversation,
    me: Uuid,
    emoji: &str,
    now: f64,
) -> Result<(), Refusal> {
    if !conv.can_react {
        return Err(Refusal::NoReactions);
    }
    let (id, given) = client.with_state(|s| {
        let newest = newest(s, conv.channel, conv.peer.is_none())?;
        Ok((newest.id, newest.reacted(emoji, me)))
    })?;
    let mut votes = pane.intents.iter();
    let vote = votes.find(|((of, voted), _)| *of == id && same_reaction(voted, emoji));
    if !vote.map_or(given, |(_, (add, _))| *add) {
        actions::react(ctx, client, pane, me, id, emoji, true, now);
    }
    Ok(())
}

/// The newest message of the list, which `folds` those of blocked people.
fn newest(state: &State, channel: Uuid, folds: bool) -> Result<&Message, Refusal> {
    let history = state.messages(channel).ok_or(Refusal::NoMessage)?;
    if !history.pending.is_empty() {
        return Err(Refusal::Unsent);
    }
    let mut newest = history.messages.iter().rev();
    newest
        .find(|m| !folds || !state.blocks_user(m.author.id))
        .ok_or(Refusal::NoMessage)
}

#[cfg(test)]
mod tests {
    use gelabber_client::{OutgoingFile, PendingMessage, Voice};

    use super::*;

    /// A voice message has no text (GEL-309): the one before it is edited,
    /// also while it still goes out.
    #[test]
    fn a_replacement_passes_over_a_voice_message_on_its_way() {
        let (me, channel, sent) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let hallo: Message = serde_json::from_value(serde_json::json!({
            "id": sent,
            "channel_id": channel,
            "author": {"id": me, "name": "Lena", "avatar_url": null},
            "content": "Halo",
            "created_at": "2026-11-05T16:01:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .unwrap();
        let mut voice = PendingMessage::new(channel, String::new(), hallo.created_at);
        voice.files = vec![OutgoingFile {
            filename: "Sprachnachricht.ogg".into(),
            content_type: "audio/ogg".into(),
            data: std::sync::Arc::new(Vec::new()),
            description: None,
            voice: Some(Voice::new(1_000, &[0; 100])),
            spoiler: false,
        }];
        let mut history = ChannelMessages::default();
        history.messages = vec![hallo];
        history.pending = vec![voice];
        let replaced =
            |history: &ChannelMessages| replaced(history, None, me, &[], "Halo", "Hallo");
        assert_eq!(replaced(&history), Ok((sent, Some("Hallo".into()))));

        history.pending[0].files[0].voice = None;
        assert_eq!(replaced(&history), Err(Refusal::Unsent));
    }
}
