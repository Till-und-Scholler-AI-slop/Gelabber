//! Members (web/src/i18n/catalogs/members.ts): the member list, profile
//! dialogs, and kick and ban. Where a row says where someone sits, the
//! wording is the web's voice `stateIcons.*`.

use crate::{Locale, get, plural};

crate::strings! {
    panel_title = "Mitglieder" | "Members";
    row_you = "Du" | "You";
    row_live = "Live" | "Live";
    row_a_voice_channel = "einem Sprachkanal" | "a voice channel";
    row_in_voice = "Im Sprachkanal" | "In a voice channel";

    card_away = "Abwesend" | "Away";
    /// A deactivated account's row and card (GEL-287).
    deactivated = "Deaktiviert" | "Deactivated";
    /// After a bot's name, and the member list's group of them (GEL-292).
    bot = "Bot" | "Bot";
    bots = "Bots" | "Bots";
    /// After the name a webhook's message goes by (GEL-337).
    webhook = "Webhook" | "Webhook";

    /// The badges of a profile card (GEL-106): name, what it means on a
    /// card, and in the settings how one gets it.
    badge_title = "Abzeichen" | "Badges";
    badge_hint = "Sie stehen im Profil unter dem Namen. Vom Alter des Kontos zeigt es nur die höchste Stufe. Gelabber zeichnet dafür nichts auf."
        | "They sit under the name in the profile. Of the account’s age it shows only the highest step. Gelabber records nothing for them.";
    badge_operator = "Betreiber" | "Operator";
    badge_operator_meaning = "Betreibt diese Instanz." | "Runs this instance.";
    badge_operator_how = "Für Betreiber dieser Instanz, die es unter „Betrieb“ einschalten."
        | "For operators of this instance who turn it on under “Operations”.";
    badge_owner = "Server-Inhaber" | "Server owner";
    badge_owner_meaning = "Inhaber dieses Servers." | "Owner of this server.";
    badge_owner_how = "Für den Inhaber eines Servers, in Profilen, die dort geöffnet werden."
        | "For the owner of a server, in profiles opened from there.";

    profile_own = "Dein Profil" | "Your profile";
    profile_server = "Server" | "Server";
    /// On the card: it shows values set for this server (GEL-94).
    card_server_profile = "Serverprofil" | "Server profile";
    profile_membership = "Mitgliedschaft" | "Membership";
    profile_owner = "Inhaber" | "Owner";
    profile_member = "Mitglied" | "Member";
    profile_since = "Dabei seit" | "Member since";
    profile_roles = "Rollen" | "Roles";
    profile_created = "Konto erstellt" | "Account created";
    /// What the viewer and the person share (GEL-102).
    profile_friends_since = "Befreundet seit" | "Friends since";
    profile_mutual_servers = "Gemeinsame Server" | "Mutual servers";
    profile_mutual_friends = "Gemeinsame Freunde" | "Mutual friends";
    profile_edit_roles = "Rollen bearbeiten" | "Edit roles";
    profile_edit = "Profil bearbeiten" | "Edit profile";
    profile_message = "Nachricht senden" | "Send message";
    profile_opening = "Unterhaltung wird geöffnet…" | "Opening conversation…";
    profile_report = "Melden" | "Report";
    profile_copy_username = "Benutzernamen kopieren" | "Copy username";
    /// An uploaded picture on a profile card, which opens it large (GEL-332).
    profile_enlarge_picture = "Profilbild vergrößern" | "Enlarge profile picture";

    moderation_title = "Moderation" | "Moderation";
    moderation_kick = "Vom Server entfernen" | "Remove from server";
    moderation_ban = "Sperren" | "Ban";
    moderation_kick_message = "Mit einem neuen Einladungslink ist ein erneuter Beitritt möglich."
        | "They can rejoin with a new invite link.";
    /// The kick and ban questions' field; the reason shows in the audit
    /// log (GEL-140).
    moderation_reason_label = "Grund (optional)" | "Reason (optional)";
    /// The ban question's choice of how far back the member's messages
    /// are deleted (GEL-118).
    moderation_delete_messages = "Nachrichten löschen" | "Delete messages";
    moderation_delete_none = "Keine" | "None";
    moderation_delete_hour = "Letzte Stunde" | "Last hour";
    moderation_delete_day = "Letzte 24 Stunden" | "Last 24 hours";
    moderation_delete_week = "Letzte 7 Tage" | "Last 7 days";
    /// A timeout (GEL-113): the menu's entries, the dialog's choices and
    /// its button.
    moderation_timeout = "Auszeit …" | "Timeout …";
    moderation_timeout_lift = "Auszeit aufheben" | "Lift timeout";
    /// Takes the member's nickname in the server away (GEL-91).
    moderation_nickname_reset = "Spitznamen zurücksetzen" | "Reset nickname";
    /// The owner hands the server to the member (GEL-134).
    moderation_transfer = "Besitz übertragen" | "Transfer ownership";
    moderation_timeout_give = "Auszeit geben" | "Give timeout";
    moderation_timeout_duration = "Dauer" | "Duration";
    moderation_timeout_60s = "60 Sekunden" | "60 seconds";
    moderation_timeout_5m = "5 Minuten" | "5 minutes";
    moderation_timeout_10m = "10 Minuten" | "10 minutes";
    moderation_timeout_1h = "1 Stunde" | "1 hour";
    moderation_timeout_1d = "1 Tag" | "1 day";
    moderation_timeout_1w = "1 Woche" | "1 week";
}

/// "Auszeit für {name}": the timeout dialog's title (GEL-113).
pub fn moderation_timeout_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Auszeit für {name}"),
        Locale::En => format!("Timeout for {name}"),
    }
}

/// "Auszeit bis {Zeit}": the mark beside a member with a timeout (GEL-113).
pub fn timeout_mark(time: &str) -> String {
    match get() {
        Locale::De => format!("Auszeit bis {time}"),
        Locale::En => format!("Timeout until {time}"),
    }
}

/// A member row's accessible name and tooltip.
pub fn row_profile_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Profil von {name}"),
        Locale::En => format!("{name}’s profile"),
    }
}

/// A server tag in a row's accessible name (GEL-98).
pub fn tag_label(tag: &str) -> String {
    match get() {
        Locale::De => format!("Server-Tag {tag}"),
        Locale::En => format!("server tag {tag}"),
    }
}

/// A server tag's button: a click opens the server's listing.
pub fn tag_title(tag: &str) -> String {
    match get() {
        Locale::De => format!("Server-Tag {tag}: Server ansehen"),
        Locale::En => format!("Server tag {tag}: view server"),
    }
}

/// The owner's row: its accessible name and tooltip (GEL-321).
pub fn row_owner_profile_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Profil von {name}, Inhaber"),
        Locale::En => format!("{name}’s profile, owner"),
    }
}

/// The badge for an account `years` full years old (GEL-106).
pub fn badge_age(years: u64) -> String {
    match get() {
        Locale::De => format!("{years} {} dabei", plural(years, "Jahr", "Jahre")),
        Locale::En => format!("{years}-year account"),
    }
}

/// What it means on a card.
pub fn badge_age_meaning(years: u64) -> String {
    match get() {
        Locale::De => format!(
            "Das Konto ist mindestens {years} {} alt.",
            plural(years, "Jahr", "Jahre")
        ),
        Locale::En => format!(
            "The account is at least {years} {} old.",
            plural(years, "year", "years")
        ),
    }
}

/// How one gets it, in the settings.
pub fn badge_age_how(years: u64) -> String {
    match get() {
        Locale::De => format!(
            "Für Konten, die mindestens {years} {} alt sind.",
            plural(years, "Jahr", "Jahre")
        ),
        Locale::En => format!(
            "For accounts at least {years} {} old.",
            plural(years, "year", "years")
        ),
    }
}

/// "Live in {channel}".
pub fn row_live_in(channel: &str) -> String {
    match get() {
        Locale::De => format!("Live in {channel}"),
        Locale::En => format!("Live in {channel}"),
    }
}

/// The profile dialog's title for someone else.
pub fn profile_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Profil von {name}"),
        Locale::En => format!("{name}’s profile"),
    }
}

/// For moderators: the server's search for what the member wrote (GEL-144).
pub fn profile_messages(name: &str) -> String {
    match get() {
        Locale::De => format!("Nachrichten von {name}"),
        Locale::En => format!("Messages by {name}"),
    }
}

/// How many shared servers or friends a profile leaves out (GEL-102).
pub fn profile_mutual_more(count: u64) -> String {
    match get() {
        Locale::De => format!("und {count} weitere"),
        Locale::En => format!("and {count} more"),
    }
}

/// The voice channel the person sits in.
pub fn profile_in_room(channel: &str) -> String {
    match get() {
        Locale::De => format!("In {channel}"),
        Locale::En => format!("In {channel}"),
    }
}

/// The voice channel the person is live in.
pub fn profile_live_in(channel: &str) -> String {
    match get() {
        Locale::De => format!("Live in {channel}"),
        Locale::En => format!("Live in {channel}"),
    }
}

/// "{name} vom Server entfernen?"
pub fn moderation_kick_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} vom Server entfernen?"),
        Locale::En => format!("Remove {name} from the server?"),
    }
}

/// "{name} sperren?"
pub fn moderation_ban_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} sperren?"),
        Locale::En => format!("Ban {name}?"),
    }
}

/// A row's voice state (web voice `stateIcons.deafenedIn`).
pub fn row_deafened_in(channel: &str) -> String {
    match get() {
        Locale::De => format!("Taub in {channel}"),
        Locale::En => format!("Deafened in {channel}"),
    }
}

/// web voice `stateIcons.mutedIn`.
pub fn row_muted_in(channel: &str) -> String {
    match get() {
        Locale::De => format!("Stumm in {channel}"),
        Locale::En => format!("Muted in {channel}"),
    }
}

/// web voice `stateIcons.inChannel`.
pub fn row_in_channel(channel: &str) -> String {
    match get() {
        Locale::De => format!("In {channel}"),
        Locale::En => format!("In {channel}"),
    }
}

/// Under the ban's question.
pub fn moderation_ban_message(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} kann nicht wieder beitreten."),
        Locale::En => format!("{name} can’t join again."),
    }
}
