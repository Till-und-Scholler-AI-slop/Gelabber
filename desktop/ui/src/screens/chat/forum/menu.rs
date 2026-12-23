//! What the reader may do with a post (web forums/PostMenu.tsx).

use gelabber_client::{Client, Permission, PostPatch, ReadTarget};
use gelabber_i18n::{chat, forums as texts, notifications, shell};
use uuid::Uuid;

use super::edit::Part;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::chat::clipboard;
use crate::screens::chat::writing::Writing;
use crate::screens::shell::{dialogs, overlays};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PostAct {
    MarkRead,
    Follow(bool),
    CopyLink,
    Edit(Part),
    Pin(bool),
    Close(bool),
    Delete,
}

pub enum Entry {
    Separator,
    Act {
        act: PostAct,
        label: &'static str,
        icon: Icon,
        disabled: bool,
    },
}

/// None for a post that is gone, which closes the menu.
pub fn entries(ctx: &egui::Context, app: &AppCtx, post: Uuid) -> Vec<Entry> {
    let now = app.client.http().server_now();
    let entry = |act, label, icon| Entry::Act {
        act,
        label,
        icon,
        disabled: false,
    };
    app.client.with_state(|s| {
        let Some(card) = s.posts.get(&post) else {
            return Vec::new();
        };
        let Some((detail, forum)) = s
            .detail(card.server_id)
            .and_then(|d| Some((d, d.channels.iter().find(|c| c.id == card.forum_id)?)))
        else {
            return Vec::new();
        };
        let unread = s.read.get(&post).is_some_and(|row| row.unread_count > 0);
        let follow = if card.following {
            entry(
                PostAct::Follow(false),
                texts::post_unfollow(),
                Icon::BellOff,
            )
        } else {
            entry(PostAct::Follow(true), texts::post_follow(), Icon::Bell)
        };
        let mut out = vec![
            Entry::Act {
                act: PostAct::MarkRead,
                label: shell::row_menu_mark_read(),
                icon: Icon::CheckCheck,
                disabled: !unread,
            },
            follow,
            entry(PostAct::CopyLink, chat::place_link_copy(), Icon::Link),
        ];
        let mine = s.me().is_some_and(|me| me.id == card.author.id);
        let writes = mine && Writing::of(ctx, s, detail, forum, now).can_write();
        let moderates = detail.server.can(Permission::ManageMessages);
        let mut edits = Vec::new();
        if writes {
            let act = PostAct::Edit(Part::Title);
            edits.push(entry(act, texts::post_edit_title(), Icon::Pencil));
        }
        if (writes || moderates) && !forum.tags.is_empty() {
            let act = PostAct::Edit(Part::Tags);
            edits.push(entry(act, texts::post_edit_tags(), Icon::Tag));
        }
        if detail.server.may_pin() {
            let label = if card.pinned {
                texts::post_unpin()
            } else {
                texts::post_pin()
            };
            edits.push(entry(PostAct::Pin(!card.pinned), label, Icon::Pin));
        }
        if moderates {
            let label = if card.closed {
                texts::post_reopen()
            } else {
                texts::post_close()
            };
            edits.push(entry(PostAct::Close(!card.closed), label, Icon::Lock));
            edits.push(entry(PostAct::Delete, texts::post_delete(), Icon::Trash));
        }
        if !edits.is_empty() {
            out.push(Entry::Separator);
            out.extend(edits);
        }
        out
    })
}

pub fn run(ctx: &egui::Context, app: &mut AppCtx, post: Uuid, act: PostAct) {
    let client = app.client;
    let Some((card, title)) = client.with_state(|s| {
        let card = s.posts.get(&post)?;
        Some((card.clone(), s.post_title(card)))
    }) else {
        return;
    };
    match act {
        PostAct::MarkRead => client.mark_read_with_undo(
            ReadTarget::Conversation(post),
            notifications::done_marked_read(&title),
        ),
        PostAct::Follow(on) => client.follow_post(post, on),
        PostAct::CopyLink => {
            let path = crate::route::Route::Channel(card.server_id, post).path();
            clipboard::copy_place_link(ctx, &client.http().url(&path), app.toasts);
        }
        PostAct::Edit(part) => dialogs::open_post_edit(ctx, &card, part),
        PostAct::Pin(pinned) => client.update_post(
            post,
            PostPatch {
                pinned: Some(pinned),
                ..PostPatch::default()
            },
        ),
        PostAct::Close(closed) => set_closed(client, post, closed),
        PostAct::Delete => overlays::ask(
            ctx,
            overlays::Question::danger(
                texts::post_delete_title(),
                Some(&texts::post_delete_text(&title)),
                texts::post_delete(),
                overlays::ConfirmAction::DeletePost {
                    forum: card.forum_id,
                    post,
                },
            ),
        ),
    }
}

pub(super) fn set_closed(client: &Client, post: Uuid, closed: bool) {
    client.update_post(
        post,
        PostPatch {
            closed: Some(closed),
            ..PostPatch::default()
        },
    );
}
