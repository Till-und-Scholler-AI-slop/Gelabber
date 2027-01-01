//! "Nachricht löschen?" (GEL-108; components/MessageExcerpt.tsx): which
//! message goes, that it goes for good, and how to skip the question.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use egui::{Color32, Ui};
use gelabber_client::{Client, Message};
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use super::mentions::{self, Channels};
use super::pane::PaneState;
use super::{markdown, poll, time};
use crate::text::{BODY, META, TextStyle};
use crate::theme::Theme;
use crate::widgets::{Button, Modal, announce};

/// Lines and characters of the message at most, as on the web.
const LINES_MAX: usize = 3;
const CHARS_MAX: usize = 200;

/// The message's first lines as plain text, spoilers masked; what it is
/// where it has no text, and empty for files alone.
pub(crate) fn excerpt(
    message: &Message,
    names: &HashMap<String, String>,
    channels: &Channels,
) -> String {
    let lines = match poll::plain_line(message) {
        Some(line) => vec![line],
        None => markdown::plain_lines(&message.content)
            .iter()
            .map(|line| mentions::readable(line, names, channels))
            .collect(),
    };
    if lines.is_empty() {
        return match (message.voice(), &message.gif) {
            (Some(voice), _) => voice.name(),
            (None, Some(_)) => "GIF".into(),
            (None, None) => String::new(),
        };
    }
    let text = lines[..lines.len().min(LINES_MAX)].join("\n");
    let cut: String = text.chars().take(CHARS_MAX).collect();
    if cut == text && lines.len() <= LINES_MAX {
        text
    } else {
        format!("{}…", cut.trim_end()) // i18n-ok
    }
}

/// Deletes the message: an own one at once, with "Rückgängig"; someone
/// else's after the question, which `skip` (Umschalt) leaves out.
pub(super) fn delete(client: &Client, pane: &mut PaneState, id: Uuid, skip: bool) {
    let mine = client.with_state(|s| {
        let me = s.me().map(|u| u.id);
        s.find_message(id).is_some_and(|m| Some(m.author.id) == me)
    });
    if mine {
        client.delete_with_undo(id, texts::delete_done().to_owned());
        pane.editing.take_if(|(edited, _)| *edited == id);
    } else if skip {
        client.delete_message(id);
    } else {
        pane.confirm_delete = Some(id);
    }
}

/// Asks about `pane.confirm_delete`, someone else's message.
pub(super) fn show(
    ctx: &egui::Context,
    client: &Client,
    pane: &mut PaneState,
    names: &HashMap<String, String>,
    channels: &Channels,
) {
    let Some(id) = pane.confirm_delete else {
        return;
    };
    let Some(message) = client.with_state(|s| s.find_message(id).cloned()) else {
        pane.confirm_delete = None;
        return;
    };
    let title = texts::delete_title_other(message.author.shown_name());
    let text = excerpt(&message, names, channels);
    let now = client.http().server_now();
    let mut confirm = false;
    let mut cancel = false;
    let output = Modal::new(("delete", id), &title).show(
        ctx,
        |ui| {
            let c = Theme::of(ui.ctx()).c;
            ui.spacing_mut().item_spacing.y = 10.0;
            message_box(ui, &message, &text, now);
            label(ui, texts::delete_message(), BODY, c.muted);
        },
        Some(&mut |ui: &mut Ui| {
            confirm |= ui.add(Button::new(common::delete()).danger()).clicked();
            cancel |= ui.add(Button::new(common::cancel()).ghost()).clicked();
        }),
    );
    if confirm {
        client.delete_message(id);
    }
    if confirm || cancel || output.close_requested {
        pane.confirm_delete = None;
    }
}

/// A text of the question, which screen readers hear too.
pub(super) fn label(ui: &mut Ui, text: &str, style: TextStyle, color: Color32) {
    let response = crate::text::label(ui, text, style, color);
    announce(&response, egui::Role::Label, text);
}

/// Which message a question is about, `text` its excerpt.
pub(super) fn message_box(ui: &mut Ui, message: &Message, text: &str, now: DateTime<Utc>) {
    let c = Theme::of(ui.ctx()).c;
    let quote = egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 12,
            ..egui::Margin::ZERO
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let who = crate::text::Rich::new(BODY).push(
                message.author.shown_name(),
                BODY.weight(600.0),
                c.text,
            );
            let who = crate::bot_label::push(ui, who, message.author.kind())
                .push(
                    &format!("  {}", time::format_when(message.created_at, now)),
                    META,
                    c.muted,
                )
                .wrap(ui.available_width())
                .layout(ui);
            let response = crate::text::show(ui, &who);
            announce(&response, egui::Role::Label, &who.visible_text());
            if !text.is_empty() {
                label(ui, text, BODY, c.text);
            }
            // A voice message is named by its excerpt already.
            let files = message.attachments.iter().filter(|f| f.voice.is_none());
            let files = files.count() as u64;
            if files > 0 {
                label(ui, &texts::delete_attachments(files), META, c.muted);
            }
        });
    // The bar of a quote in the chat.
    let bar = quote
        .response
        .rect
        .with_max_x(quote.response.rect.left() + 2.0);
    ui.painter().rect_filled(bar, 1.0, c.border_strong);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(content: &str) -> String {
        let message: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::nil(), "channel_id": Uuid::nil(),
            "author": {"id": Uuid::nil(), "name": "Lena", "avatar_url": null},
            "content": content,
            "created_at": "2026-11-05T16:21:00Z", "edited_at": null, "revision": 0, "created_order": 1,
        }))
        .expect("a message");
        excerpt(&message, &HashMap::new(), &Channels::new())
    }

    /// The same cases as web/src/messages/excerpt.test.ts.
    #[test]
    fn the_excerpt_is_the_first_lines_with_spoilers_masked() {
        assert_eq!(said("eins\n\n**zwei**\ndrei"), "eins\nzwei\ndrei");
        assert_eq!(said("eins\nzwei\ndrei\nvier"), "eins\nzwei\ndrei…");
        assert_eq!(said(&"😀".repeat(200)), "😀".repeat(200));
        assert_eq!(said(&"😀".repeat(201)), format!("{}…", "😀".repeat(200)));
        assert_eq!(said("sag ||Snape\nstirbt|| nicht"), "sag ▒▒▒ nicht");
        assert_eq!(said(""), "");
    }
}
