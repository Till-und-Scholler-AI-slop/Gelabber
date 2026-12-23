//! Forum channels (GEL-272, web/src/i18n/catalogs/forums.ts): the list of
//! posts, a post, the new post and a forum's tags.

use crate::{Locale, get, plural};

crate::strings! {
    list_new = "Neuer Beitrag" | "New post";
    list_sort = "Sortieren" | "Sort";
    list_sort_activity = "Letzte Aktivität" | "Latest activity";
    list_sort_newest = "Neueste" | "Newest";
    list_here = "Dieses Forum" | "This forum";
    list_here_channel = "Dieser Kanal" | "This channel";
    list_no_files = "Du darfst hier keine Dateien senden." | "You can’t send files here.";
    list_back = "Zurück zu den Beiträgen" | "Back to the posts";
    list_tags = "Nach Tags filtern" | "Filter by tag";
    list_posts = "Beiträge" | "Posts";
    list_empty = "Noch keine Beiträge" | "No posts yet";
    list_empty_filtered = "Keine Beiträge mit diesen Tags" | "No posts with these tags";
    list_failed = "Die Beiträge konnten nicht geladen werden." | "The posts could not be loaded.";
    list_more = "Weitere Beiträge laden" | "Load more posts";
    list_loading_more = "Lädt…" | "Loading…";
    card_pinned = "Angepinnt" | "Pinned";
    card_closed = "Geschlossen" | "Closed";
    card_blocked = "Beitrag einer blockierten Person" | "Post by someone you blocked";
    post_follow = "Folgen" | "Follow";
    post_following = "Folge ich" | "Following";
    post_follow_hint = "Du bekommst neue Antworten als ungelesen und als Benachrichtigung."
        | "New replies show as unread and notify you.";
    post_unfollow = "Nicht mehr folgen" | "Stop following";
    post_here = "Dieser Beitrag" | "This post";
    post_saving = "Speichert…" | "Saving…";
    post_menu = "Aktionen für den Beitrag" | "Post actions";
    post_edit_title = "Titel ändern" | "Edit title";
    post_edit_tags = "Tags ändern" | "Edit tags";
    post_pin = "Beitrag anpinnen" | "Pin post";
    post_unpin = "Beitrag abpinnen" | "Unpin post";
    post_close = "Beitrag schließen" | "Close post";
    post_reopen = "Beitrag wieder öffnen" | "Reopen post";
    post_delete = "Beitrag löschen" | "Delete post";
    post_closed = "Dieser Beitrag ist geschlossen." | "This post is closed.";
    post_open = "Wieder öffnen" | "Reopen";
    post_delete_title = "Beitrag löschen?" | "Delete post?";
    post_failed = "Der Beitrag konnte nicht geladen werden." | "The post could not be loaded.";
    post_not_saved = "Nicht gespeichert." | "Not saved.";
    post_not_deleted = "Beitrag nicht gelöscht." | "Post not deleted.";
    post_media = "Dateien des Beitrags" | "Files of the post";
    post_previous_file = "Vorherige Datei" | "Previous file";
    post_next_file = "Nächste Datei" | "Next file";
    new_title_label = "Titel" | "Title";
    new_title_optional = "Titel (optional)" | "Title (optional)";
    new_text_label = "Text" | "Text";
    new_text_optional = "Text (optional)" | "Text (optional)";
    new_text_hint = "Du kannst den Text auch weglassen, wenn du eine Datei anhängst."
        | "You can leave the text out if you attach a file.";
    new_tags_required = "Wähle mindestens einen Tag." | "Choose at least one tag.";
    new_text_required = "Schreib einen Text oder hänge eine Datei an."
        | "Write something or attach a file.";
    new_file_hint = "Ein Beitrag braucht mindestens ein Bild, ein Video oder eine andere Datei."
        | "A post needs at least one picture, video or other file.";
    new_file_required = "Hänge mindestens eine Datei an." | "Attach at least one file.";
    new_submit = "Veröffentlichen" | "Post";
    new_submitting = "Wird veröffentlicht…" | "Posting…";
    kind = "Forum" | "Forum";
    kind_hint = "Beiträge mit Titel, Tags und eigenen Antworten"
        | "Posts with a title, tags and their own replies";
    kind_media = "Medien" | "Media";
    kind_media_hint = "Bilder, Videos und Dateien als Galerie"
        | "Pictures, videos and files as a gallery";
    guideline = "Leitfaden" | "Guidelines";
    guideline_hint = "Was hierher gehört. Steht oben im Kanal und im Fenster für neue Beiträge. Formatierung, Links, @Namen, #Kanäle und Emoji gehen wie in Nachrichten."
        | "What belongs here. Shows at the top of the channel and in the window for new posts. Formatting, links, @names, #channels and emoji work as in messages.";
    guideline_open = "Ganzen Leitfaden anzeigen" | "Show all the guidelines";
    tags_gone = "Ein gewählter Tag wurde inzwischen gelöscht."
        | "A chosen tag has been deleted in the meantime.";
    tags_label = "Tags" | "Tags";
    tags_name = "Name des Tags" | "Tag name";
    tags_emoji = "Emoji für den Tag" | "Emoji for the tag";
    tags_add = "Tag hinzufügen" | "Add tag";
    tags_remove_empty = "Tag entfernen" | "Remove tag";
    tags_require = "Neue Beiträge brauchen einen Tag" | "New posts need a tag";
    tags_name_required = "Gib dem Tag einen Namen." | "Give the tag a name.";
    tags_name_taken = "Diesen Tag gibt es schon." | "This tag already exists.";
    tags_not_saved = "Tags nicht gespeichert." | "Tags not saved.";
    error_post_closed = "Der Beitrag ist geschlossen. Es gehen keine Antworten mehr."
        | "The post is closed. It takes no more replies.";
    error_tags_full = "Der Kanal hat schon 20 Tags. Lösche zuerst einen."
        | "The channel already has 20 tags. Delete one first.";
    error_pins_full = "In diesem Kanal sind schon 50 Beiträge angepinnt. Pinne zuerst einen ab."
        | "This channel already has 50 pinned posts. Unpin one first.";
}

/// A number of replies; 1000 stands for 1000 or more.
pub fn reply_count(replies: u32) -> String {
    match replies {
        1000.. => "999+".to_owned(),
        n => n.to_string(),
    }
}

/// "3 replies".
pub fn card_replies(replies: u32) -> String {
    let count = reply_count(replies);
    let one = u64::from(replies);
    match get() {
        Locale::De => format!("{count} {}", plural(one, "Antwort", "Antworten")),
        Locale::En => format!("{count} {}", plural(one, "reply", "replies")),
    }
}

/// "3 unread replies", on a followed post.
pub fn card_unread(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "{count} {}",
            plural(count, "ungelesene Antwort", "ungelesene Antworten")
        ),
        Locale::En => format!(
            "{count} {}",
            plural(count, "unread reply", "unread replies")
        ),
    }
}

/// "2 files", of the first message.
pub fn card_files(count: u64) -> String {
    match get() {
        Locale::De => format!("{count} {}", plural(count, "Datei", "Dateien")),
        Locale::En => format!("{count} {}", plural(count, "file", "files")),
    }
}

/// What a post without a title is called: whose it is.
pub fn post_untitled(author: &str) -> String {
    match get() {
        Locale::De => format!("Beitrag von {author}"),
        Locale::En => format!("Post by {author}"),
    }
}

/// The way from a post to its forum.
pub fn post_back(forum: &str) -> String {
    match get() {
        Locale::De => format!("Zurück zu {forum}"),
        Locale::En => format!("Back to {forum}"),
    }
}

/// The question before a post is deleted.
pub fn post_delete_text(title: &str) -> String {
    match get() {
        Locale::De => format!(
            "„{title}“ und alle Antworten werden gelöscht. Das lässt sich nicht rückgängig machen."
        ),
        Locale::En => {
            format!("“{title}” and all its replies will be deleted. This can’t be undone.")
        }
    }
}

/// The post that was open is deleted.
pub fn post_gone(title: &str) -> String {
    match get() {
        Locale::De => format!("Der Beitrag „{title}“ wurde gelöscht."),
        Locale::En => format!("The post “{title}” was deleted."),
    }
}

/// What tags are for, and how many a forum has room for.
pub fn tags_hint(max: usize) -> String {
    match get() {
        Locale::De => format!(
            "Damit lassen sich die Beiträge filtern. Höchstens {max}. Ein entfernter Tag verschwindet auch von allen Beiträgen."
        ),
        Locale::En => format!(
            "Members can filter the posts by them. {max} at most. A removed tag also goes from every post."
        ),
    }
}

/// Removes the tag `name`.
pub fn tags_remove(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ entfernen"),
        Locale::En => format!("Remove “{name}”"),
    }
}

/// How a forum's name is saved.
pub fn saved_as(name: &str) -> String {
    match get() {
        Locale::De => format!("Wird gespeichert als {name}"),
        Locale::En => format!("Will be saved as {name}"),
    }
}

/// A post where a channel is named; one without a title goes by its channel.
pub fn place(forum: &str, title: &str) -> String {
    if title.is_empty() {
        return forum.to_owned();
    }
    format!("{forum} › {title}")
}
