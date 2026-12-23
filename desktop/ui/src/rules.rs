//! Client-side checks and the error copy of web/src/auth/rules.ts and
//! useFormErrors.ts, so forms answer exactly like the web.

use std::collections::BTreeMap;

use gelabber_client::store::SendStage;
use gelabber_client::{ApiError, AttachmentLimits, Measure, NetworkFault};
use gelabber_i18n::{auth, chat, forums, polls, server_settings, servers};

use crate::screens::chat::time::format_clock;

pub const PASSWORD_MIN: usize = 8;
pub const PASSWORD_MAX: usize = 128;
pub const NAME_MAX: usize = 64;
pub const EMAIL_MAX: usize = 254;

/// `validateEmail`: a field code or `None`.
pub fn validate_email(raw: &str) -> Option<&'static str> {
    let value = raw.trim().to_lowercase();
    if value.is_empty() {
        return Some("required");
    }
    if value.chars().count() > EMAIL_MAX {
        return Some("too_long");
    }
    let (Some(at), Some(last)) = (value.find('@'), value.rfind('@')) else {
        return Some("invalid");
    };
    if at == 0 || at != last {
        return Some("invalid");
    }
    let domain = &value[at + 1..];
    if domain.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || value.chars().any(char::is_whitespace)
    {
        return Some("invalid");
    }
    None
}

/// `validatePassword`.
pub fn validate_password(raw: &str) -> Option<&'static str> {
    let count = raw.chars().count();
    if count == 0 {
        Some("required")
    } else if count < PASSWORD_MIN {
        Some("too_short")
    } else if count > PASSWORD_MAX {
        Some("too_long")
    } else {
        None
    }
}

/// `validateName`.
pub fn validate_name(raw: &str) -> Option<&'static str> {
    let value = raw.trim();
    if value.is_empty() {
        Some("required")
    } else if value.chars().count() > NAME_MAX {
        Some("too_long")
    } else if value.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        Some("invalid")
    } else {
        None
    }
}

pub const ROLE_NAME_MAX: usize = 32;

/// The longest description of a role (GEL-163).
pub const ROLE_DESCRIPTION_MAX: usize = 100;

/// How many custom roles a server may have (the API's `ROLES_MAX`).
pub const ROLES_MAX: usize = 50;

/// Names of the two fixed roles in both languages; no custom role takes one.
pub const RESERVED_ROLE_NAMES: [&str; 4] = [
    "Alle Mitglieder", // i18n-ok: compared, never shown
    "All members",     // i18n-ok
    "Inhaber",         // i18n-ok
    "Owner",           // i18n-ok
];

/// `validateRoleName` (web/src/servers/rules.ts): trimmed, 1–32
/// characters, no control characters, not a fixed role's name and not the
/// name of another role (`others`), both ignoring case.
pub fn validate_role_name(raw: &str, others: &[&str]) -> Option<&'static str> {
    let value = raw.trim();
    if value.is_empty() {
        return Some("required");
    }
    if value.chars().count() > ROLE_NAME_MAX {
        return Some("too_long");
    }
    if value.chars().any(char::is_control) {
        return Some("invalid");
    }
    let lower = value.to_lowercase();
    RESERVED_ROLE_NAMES
        .iter()
        .chain(others)
        .any(|name| name.to_lowercase() == lower)
        .then_some("taken")
}

/// The label a form shows for a field; `None` for fields no form shows.
fn field_label(field: &str) -> Option<&'static str> {
    Some(match field {
        "email" => auth::field_label_email(),
        "password" => auth::field_label_password(),
        "current_password" => auth::field_label_current_password(),
        "code" => auth::field_label_code(),
        "name" => auth::field_label_name(),
        "username" => auth::field_label_username(),
        "avatar_url" => auth::field_label_avatar_url(),
        "bio" => auth::field_label_bio(),
        "pronouns" => auth::field_label_pronouns(),
        "status_text" => auth::field_label_status_text(),
        "status_emoji" => auth::field_label_status_emoji(),
        "status_until" => auth::field_label_status_until(),
        "accent_color" => auth::field_label_accent_color(),
        "banner_color" => auth::field_label_banner_color(),
        "banner_url" => auth::field_label_banner_url(),
        "avatar_decoration" => auth::field_label_avatar_decoration(),
        "profile_effect" => auth::field_label_profile_effect(),
        "card_frame" => auth::field_label_card_frame(),
        "card_tinted" => auth::field_label_card_tinted(),
        "kind" => auth::field_label_kind(),
        "category_id" => auth::field_label_category_id(),
        "member_permissions" => auth::field_label_member_permissions(),
        "max_uses" => auth::field_label_max_uses(),
        "expires_in_hours" => auth::field_label_expires_in_hours(),
        "content" | "message" | "text" => auth::field_label_content(),
        "filename" => auth::field_label_filename(),
        "content_type" => auth::field_label_content_type(),
        "size" => auth::field_label_size(),
        "attachment_ids" => auth::field_label_attachment_ids(),
        "gif" => auth::field_label_gif(),
        "q" => auth::field_label_q(),
        "token" => auth::field_label_token(),
        "color" => auth::field_label_color(),
        "permissions" => auth::field_label_member_permissions(),
        "roles" => auth::field_label_roles(),
        "role_ids" => auth::field_label_role_ids(),
        "invitation" => auth::field_label_invitation(),
        "details" => auth::field_label_details(),
        "reason" => auth::field_label_reason(),
        "description" => auth::field_label_description(),
        "title" => servers::events_title(),
        "starts_at" => servers::events_start(),
        "ends_at" => servers::events_end(),
        "channel_id" => servers::events_channel(),
        "welcome_text" => gelabber_i18n::server_settings::welcome_text_label(),
        "rules_text" => servers::rules_label(),
        "topic" => servers::channel_topic_label(),
        "content_warning" => servers::channel_warning_label(),
        "tag_ids" => forums::tags_label(),
        "language" => auth::field_label_language(),
        "note" => auth::field_label_note(),
        "expires_in_days" => auth::field_label_expires_in_days(),
        "question" => polls::question(),
        "answers" => polls::answers(),
        "duration_hours" => polls::duration(),
        _ => return None,
    })
}

/// Paging and filtering parameters of lists; no form shows them.
const LIST_FIELDS: [&str; 5] = ["before", "after", "limit", "offset", "filter"];

/// `labelled`: "{label}: …" for a field a form shows, else a sentence that
/// names what failed (GEL-216).
fn labelled(field: &str, sentence: fn(&str) -> String) -> String {
    if LIST_FIELDS.contains(&field) {
        return auth::field_error_list().into();
    }
    if field == "user_id" {
        return auth::field_error_person().into();
    }
    match field_label(field) {
        Some(label) => sentence(label),
        None => auth::field_error_request().into(),
    }
}

/// `fieldMessage(field, code, limits)`: a file or message over the size
/// limit names the server's `limits` (GEL-614); any other code as
/// [`field_message`], which names none, as the server's own refusal says
/// none.
pub fn attachment_message(field: &str, code: &str, limits: AttachmentLimits) -> String {
    match (field, code) {
        ("size", "too_long") => auth::field_error_file_too_large(&format_quota_bytes(limits.file)),
        (_, "too_large") => auth::field_error_too_large(&format_quota_bytes(limits.message)),
        _ => field_message(field, code),
    }
}

/// `fieldMessage(field, code)`.
pub fn field_message(field: &str, code: &str) -> String {
    // Server settings › Sicherheit (GEL-154) and usernames (GEL-269).
    match (field, code) {
        ("mention_limit", _) => return server_settings::safety_mention_invalid().into(),
        ("blocked_name_words", "too_many") => {
            return server_settings::safety_words_too_many().into();
        }
        ("blocked_name_words", "too_long") => {
            return server_settings::safety_words_too_long().into();
        }
        ("blocked_name_words", _) => return server_settings::safety_words_invalid().into(),
        ("tag_ids", "invalid") => return forums::tags_gone().into(),
        ("username", "required") => return auth::field_error_username_required().into(),
        ("username", "too_short") => return auth::field_error_username_too_short().into(),
        ("username", "too_long") => return auth::field_error_username_too_long().into(),
        ("username", "invalid") => return auth::field_error_username_invalid().into(),
        ("username", "taken") => return auth::field_error_username_taken().into(),
        ("username", "unknown") => return auth::field_error_username_unknown().into(),
        ("age_confirmed", "required") => return auth::field_error_age_unconfirmed().into(),
        ("email", "unchanged") => return auth::field_error_email_unchanged().into(),
        // The code of a device waiting for approval (GEL-266).
        ("device_code", "wrong") => return auth::field_error_device_code_wrong().into(),
        ("device_code", _) => return auth::field_error_device_code_invalid().into(),
        // A role members pick, given permissions, and the reverse (GEL-163).
        ("permissions", "self_assignable") => {
            return server_settings::roles_self_assignable_lock().into();
        }
        ("self_assignable", "permissions") => {
            return server_settings::roles_self_assignable_refused().into();
        }
        // A server saved as a template link (GEL-142).
        ("template", "too_many") => return auth::field_error_template_too_many().into(),
        ("template", _) => return auth::field_error_template_invalid().into(),
        // The nickname in a server (GEL-91).
        ("nickname", "too_long") => return servers::server_profile_too_long().into(),
        ("nickname", "reserved") => return servers::server_profile_reserved().into(),
        ("nickname", _) => return servers::server_profile_invalid().into(),
        // When a scheduled message goes out (GEL-96).
        ("send_at", "too_soon") => return chat::schedule_too_soon().into(),
        ("send_at", "too_late") => return chat::schedule_too_late().into(),
        ("forward_of", "not_forwardable") => return chat::forward_refused().into(),
        ("forward_of", _) => return chat::forward_gone().into(),
        // When a reminder comes (GEL-120).
        ("remind_at", "too_soon") => return chat::schedule_too_soon().into(),
        ("remind_at", "too_late") => return chat::bookmarks_too_late().into(),
        // When an event is (GEL-280).
        ("starts_at", "too_soon") => return servers::events_start_too_soon().into(),
        ("starts_at", "too_late") => return servers::events_start_too_late().into(),
        ("ends_at", "too_soon") => return servers::events_end_too_soon().into(),
        ("ends_at", "too_late") => return servers::events_end_too_late().into(),
        // Accepting rules (GEL-160).
        ("version", "outdated") => return auth::field_error_rules_outdated().into(),
        _ => {}
    }
    match code {
        // The API's `{"invitation":"required"}` (invitation_required).
        "required" if field == "invitation" => auth::error_invitation_required().into(),
        // A file of no bytes, not a form field left out.
        "required" if field == "size" => auth::field_error_file_empty().into(),
        "required" => labelled(field, auth::field_error_required),
        "too_short" if field == "password" => auth::field_error_password_too_short(PASSWORD_MIN),
        "too_common" => auth::field_error_password_too_common().into(),
        "too_short" => labelled(field, auth::field_error_too_short),
        "too_long" if field == "size" => auth::field_error_file_too_large_for_server().into(),
        "too_long" if field == "attachment_ids" => auth::field_error_too_many_files().into(),
        "too_long" if field.starts_with("attachment_ids.") => {
            auth::field_error_too_many_pixels().into()
        }
        "too_long" => labelled(field, auth::field_error_too_long),
        "too_large" => auth::field_error_too_large_for_server().into(),
        "mismatch" => auth::field_error_mismatch().into(),
        // Only a role's name is taken by name; an address by email.
        "taken" if field == "name" => auth::field_error_role_name_taken().into(),
        "taken" => auth::field_error_taken().into(),
        // A display name ending in "(Operator)" (GEL-191).
        "reserved" => auth::field_error_name_reserved().into(),
        "wrong" if field == "code" => auth::field_error_code_wrong().into(),
        "used" => auth::field_error_code_used().into(),
        "wrong" => auth::field_error_wrong().into(),
        "stale" => auth::field_error_stale().into(),
        "count" => polls::answer_count().into(),
        "ended" => polls::has_ended().into(),
        "exclusive" => auth::field_error_exclusive().into(),
        "unavailable" => auth::field_error_unavailable().into(),
        "not_editable" => auth::field_error_not_editable().into(),
        "too_many" => auth::field_error_too_many_roles().into(),
        "self" => auth::field_error_self().into(),
        // Only a friend code is looked up by what was typed (GEL-265).
        "unknown" if field == "code" => auth::field_error_friend_code_unknown().into(),
        "request_link" => auth::field_error_request_link().into(),
        "request_mention" => auth::field_error_request_mention().into(),
        "request_text_only" => auth::field_error_request_text_only().into(),
        // Only a message's reactions have this limit: 20 different emoji.
        "limit" if field == "emoji" => auth::field_error_reaction_limit().into(),
        _ => match field {
            "email" => auth::field_error_email_invalid().into(),
            "avatar_url" => auth::field_error_avatar_url_invalid().into(),
            "accent_color" | "banner_color" => auth::field_error_color_invalid().into(),
            "bio" => auth::field_error_bio_invalid().into(),
            "pronouns" | "status_text" => auth::field_error_line_invalid().into(),
            "content_type" => auth::field_error_content_type_invalid().into(),
            "role_ids" => auth::field_error_role_ids_invalid().into(),
            "invitation" => auth::error_invitation_invalid().into(),
            "code" => auth::field_error_friend_code_invalid().into(),
            _ => labelled(field, auth::field_error_invalid),
        },
    }
}

/// `errorMessage(code)`: the form-level line for an API error code.
pub fn error_message(code: &str) -> &'static str {
    match code {
        "invalid_credentials" => auth::error_invalid_credentials(),
        "theme_conflict" => auth::error_theme_conflict(),
        "email_taken" => auth::error_email_taken(),
        "email_unverified" => auth::error_email_unverified(),
        "token_invalid" => auth::error_token_invalid(),
        "unauthenticated" => auth::error_unauthenticated(),
        "csrf_invalid" => auth::error_csrf_invalid(),
        "insecure_transport" => auth::error_insecure_transport(),
        "forbidden" => auth::error_forbidden(),
        "not_found" => auth::error_not_found(),
        "invite_invalid" => auth::error_invite_invalid(),
        "template_invalid" => auth::error_template_invalid(),
        "banned" => auth::error_banned(),
        "rate_limited" => auth::error_rate_limited(),
        "quota_exceeded" => auth::error_quota_exceeded(),
        "upstream_unavailable" => auth::error_upstream_unavailable(),
        "upstream_quota" => auth::error_upstream_quota(),
        "validation_failed" => auth::error_validation_failed(),
        "timeout" => auth::error_timeout(),
        "network" => auth::error_network(),
        "oidc_unavailable" => auth::error_oidc_unavailable(),
        "oidc_email_unverified" => auth::error_oidc_email_unverified(),
        "oidc_account_unverified" => auth::error_oidc_account_unverified(),
        "identity_taken" => auth::error_identity_taken(),
        "password_required" => auth::error_password_required(),
        "reauth_required" => auth::error_reauth_required(),
        "two_factor_on" => auth::error_two_factor_on(),
        "passkey_rejected" => auth::error_passkey_rejected(),
        "last_sign_in_method" => auth::error_last_sign_in_method(),
        "passkey_limit" => auth::error_passkey_limit(),
        "oidc_wrong_origin" => auth::error_oidc_wrong_origin(),
        "session_changed" => auth::error_session_changed(),
        "invitation_required" => auth::error_invitation_required(),
        "invitation_invalid" => auth::error_invitation_invalid(),
        "account_disabled" => auth::error_account_disabled(),
        "account_deactivated" => auth::error_account_deactivated(),
        "user_deactivated" => auth::error_user_deactivated(),
        "peer_deleted" => auth::error_peer_deleted(),
        "server_blocked" => auth::error_server_blocked(),
        "waiting_period" => auth::error_waiting_period(),
        "rules_not_accepted" => servers::rules_own(),
        "joins_paused" => auth::error_joins_paused(),
        "dms_paused" => auth::error_dms_paused(),
        "join_request_required" => auth::error_join_request_required(),
        "join_request_declined" => auth::error_join_request_declined(),
        "join_requests_full" => auth::error_join_requests_full(),
        "already_member" => auth::error_already_member(),
        "name_blocked" => auth::error_name_blocked(),
        "timed_out" => auth::error_timed_out(),
        "too_many_mentions" => auth::error_too_many_mentions_plain(),
        "dm_not_allowed" => auth::error_dm_not_allowed(),
        "message_request_pending" => auth::error_message_request_pending(),
        "message_request_limit" => auth::error_message_request_limit(),
        "already_friends" => auth::error_already_friends(),
        "friend_request_declined" => auth::error_friend_request_declined(),
        "username_change_limit" => auth::error_username_change_limit(),
        "friend_requests_full" => auth::error_friend_requests_full(),
        "blocked" => auth::error_blocked(),
        "dm_closed" => auth::error_dm_closed(),
        "blocks_full" => auth::error_blocks_full(),
        "gif_favourites_full" => auth::error_gif_favourites_full(),
        "scheduled_full" => chat::error_scheduled_full(),
        "pins_full" => chat::error_pins_full(),
        "forum_pins_full" => forums::error_pins_full(),
        "post_closed" => forums::error_post_closed(),
        "forum_tags_full" => forums::error_tags_full(),
        "bookmarks_full" => chat::error_bookmarks_full(),
        "events_full" => servers::error_events_full(),
        "whiteboard_full" => gelabber_i18n::whiteboard::full(),
        "owns_servers" => auth::error_owns_servers(),
        "export_pending" => auth::error_export_pending(),
        "update_required" => auth::error_update_required(),
        "role_hierarchy" => auth::error_role_hierarchy(),
        "permission_not_held" => auth::error_permission_not_held(),
        "own_manage_server" => auth::error_own_manage_server(),
        "administrator_owner_only" => auth::error_administrator_owner_only(),
        _ => auth::error_internal(),
    }
}

/// `shownReference`: the reference a failure's text names, and its copy
/// button copies: a server fault's id, only where the code has no sentence
/// of its own (GEL-216).
pub fn shown_reference(failure: &Failure) -> Option<&str> {
    failure
        .reference
        .as_deref()
        .filter(|_| error_message(&failure.code) == auth::error_internal())
}

/// `apiErrorMessage`: the copy of a failure with what its body adds. A
/// declined request to join names the day from which the person may ask
/// again (`retry_after` seconds from `now`), a declined friend request
/// and a username changed too often when (GEL-265, GEL-269); a server
/// fault names its reference.
pub fn failure_message(failure: &Failure, now: chrono::DateTime<chrono::Utc>) -> String {
    if failure.code == "join_request_declined"
        && let Some(wait) = failure.retry_after.filter(|w| *w > 0.0)
    {
        let at = now + chrono::Duration::milliseconds((wait * 1000.0) as i64);
        return auth::error_join_request_declined_until(&format_day(at));
    }
    if failure.code == "friend_request_declined"
        && let Some(wait) = failure.retry_after.filter(|w| *w > 0.0)
    {
        return friend_request_again(wait, now);
    }
    if failure.code == "username_change_limit"
        && let Some(wait) = failure.retry_after.filter(|w| *w > 0.0)
    {
        return auth::error_username_change_limit_in(&relative_wait(wait));
    }
    if failure.code == "too_many_mentions"
        && let Some(limit) = failure.limit
    {
        return auth::error_too_many_mentions(limit);
    }
    if let Some(reference) = shown_reference(failure) {
        return auth::error_server(reference);
    }
    if let Some(fault) = failure.network {
        return fault.text().to_owned();
    }
    error_message(&failure.code).to_owned()
}

/// `SendFailure`: a failed send's text, and whether "Erneut senden" is
/// offered: not where the same send would fail again until something else
/// changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendFailure {
    pub text: String,
    pub retry: bool,
}

/// Refusals whose reason the text names; the same send fails again.
const SEND_FINAL: [&str; 8] = [
    "dm_not_allowed",
    // Into one's own open request while a server both share pauses new
    // direct messages (GEL-157).
    "dms_paused",
    "message_request_limit",
    "message_request_pending",
    "blocked",
    "dm_closed",
    "server_blocked",
    "update_required",
];

/// Passing problems whose reason the text names; a retry can work.
const SEND_PASSING: [&str; 7] = [
    // Only scheduling one answers this (GEL-96).
    "scheduled_full",
    // A new member's wait ends by itself (GEL-157).
    "waiting_period",
    "rules_not_accepted",
    "upstream_unavailable",
    "upstream_quota",
    "unauthenticated",
    "csrf_invalid",
];

/// `sendFailure` (#581, GEL-216): why a send failed, where the server named
/// a reason; otherwise the stage's text, with status and code for a refusal
/// or a server fault's reference. `at` is when the failure came back: an
/// upload limit names the local clock time it lets uploads through again
/// (GEL-227).
pub fn send_failure(
    stage: SendStage,
    error: &ApiError,
    gif: bool,
    at: chrono::DateTime<chrono::Utc>,
) -> SendFailure {
    let fallback = stage.failed();
    let say = |text: String, retry: bool| SendFailure { text, retry };
    let ApiError::Api {
        status,
        code,
        fields,
        retry_after,
        ..
    } = error
    else {
        return say(fallback.to_owned(), true);
    };
    match fields.get("gif").and_then(|v| v.as_str()) {
        Some("invalid") => return say(chat::send_gif_gone().to_owned(), false),
        Some("unavailable") => return say(chat::composer_gifs_off().to_owned(), false),
        _ => {}
    }
    if code == "rate_limited" && error.scope() == Some(gelabber_client::LimitScope::Uploads) {
        let text = match retry_after.filter(|wait| *wait > 0.0) {
            Some(wait) => {
                let until = at + chrono::Duration::milliseconds((wait * 1000.0).ceil() as i64);
                chat::send_upload_rate_limited_wait(&format_clock(until))
            }
            None => chat::send_upload_rate_limited().to_owned(),
        };
        return say(text, true);
    }
    // The daily quota counts per UTC day: it resets at the next UTC
    // midnight, the same send fails until then.
    if code == "quota_exceeded" {
        return say(
            chat::send_quota_exceeded_at(&format_clock(next_utc_midnight(at))),
            false,
        );
    }
    if code == "rate_limited" {
        let text = match retry_after.filter(|wait| *wait > 0.0) {
            Some(wait) => chat::send_rate_limited_wait(gif, wait.ceil() as u64),
            None if gif => chat::send_gif_rate_limited().to_owned(),
            None => chat::send_rate_limited().to_owned(),
        };
        return say(text, true);
    }
    if code == "forbidden" {
        return say(chat::send_forbidden().to_owned(), false);
    }
    // The same text fails again: "Bearbeiten" takes it back to the
    // composer with its files (GEL-154).
    if code == "too_many_mentions" {
        let failure = Failure::from_api(error);
        return say(failure_message(&failure, at), false);
    }
    // A deleted channel and lost access answer alike (on purpose).
    if code == "not_found" {
        return say(chat::send_gone().to_owned(), false);
    }
    if code == "validation_failed" {
        let failure = Failure::from_api(error);
        if failure.fields.get("content").map(String::as_str) == Some("too_long") {
            return say(chat::send_too_long().to_owned(), false);
        }
        let detail: Vec<String> = failure
            .fields
            .iter()
            .map(|(field, code)| field_message(field, code))
            .collect();
        if !detail.is_empty() {
            return say(detail.join(" "), false);
        }
    }
    if SEND_FINAL.contains(&code.as_str()) {
        return say(error_message(code).to_owned(), false);
    }
    if SEND_PASSING.contains(&code.as_str()) {
        return say(error_message(code).to_owned(), true);
    }
    if (400..500).contains(status) {
        return say(format!("{fallback} ({status} {code})"), true);
    }
    say(with_reference(fallback, error), true)
}

fn with_reference(text: &str, error: &ApiError) -> String {
    let failure = Failure::from_api(error);
    match shown_reference(&failure) {
        Some(reference) => format!("{text} {}", chat::send_reference(reference)),
        None => text.to_owned(),
    }
}

/// `uploadRetryHelps`: whether uploading the files the bind turned down
/// again can help: yes where they were lost (expired, gone, of the wrong
/// size), no where the server refused a file itself (`attachment_ids.<n>`:
/// its content does not match its type, or it has too many pixels).
pub fn upload_retry_helps(error: &ApiError) -> bool {
    !Failure::from_api(error).fields.keys().any(|field| {
        field
            .strip_prefix("attachment_ids.")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// `formatSize`: "2,5 MB" ("2.5 MB" in English, one decimal, no grouping)
/// or "12 KB".
pub fn format_size(bytes: u64) -> String {
    use gelabber_i18n::{Locale, intl};
    if bytes >= 1024 * 1024 {
        let group = match gelabber_i18n::get() {
            Locale::De => '.',
            Locale::En => ',',
        };
        let mb = intl::format_number(bytes as f64 / (1024.0 * 1024.0), 1, 1).replace(group, "");
        format!("{mb} MB")
    } else {
        format!("{} KB", ((bytes as f64 / 1024.0).round() as u64).max(1))
    }
}

/// The first instant of the UTC day after `at`'s: when the daily upload
/// quota starts again.
pub fn next_utc_midnight(at: chrono::DateTime<chrono::Utc>) -> chrono::DateTime<chrono::Utc> {
    (at.date_naive() + chrono::Days::new(1))
        .and_time(chrono::NaiveTime::MIN)
        .and_utc()
}

/// A size in the upload quota's line (GEL-227): "0 MB", whole KB under
/// 1 MiB ("12 KB"), whole MB under 1 GiB ("320 MB"), else GB with at most
/// one decimal ("1 GB", "1,5 GB"; "1.5 GB" in English). Binary units, no
/// grouping.
pub fn format_quota_bytes(bytes: u64) -> String {
    use gelabber_i18n::{Locale, intl};
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * KIB;
    const GIB: f64 = MIB * KIB;
    let group = match gelabber_i18n::get() {
        Locale::De => '.',
        Locale::En => ',',
    };
    let value = bytes as f64;
    let (number, unit) = if bytes == 0 {
        (0.0, "MB")
    } else if value < MIB {
        ((value / KIB).round().max(1.0), "KB")
    } else if value < GIB {
        ((value / MIB).round(), "MB")
    } else {
        (value / GIB, "GB")
    };
    let digits = usize::from(unit == "GB");
    let shown = intl::format_number(number, 0, digits).replace(group, "");
    format!("{shown} {unit}")
}

/// `uploadQuota.used` / `uploadQuota.unlimited`: the settings line of
/// today's uploads.
pub fn upload_quota_line(quota: &gelabber_client::UploadQuota) -> String {
    use gelabber_i18n::settings;
    let used = format_quota_bytes(quota.used);
    match quota.limit {
        Some(limit) => settings::upload_quota_used(
            &used,
            &format_quota_bytes(limit),
            &format_clock(quota.resets_at),
        ),
        None => settings::upload_quota_unlimited(&used),
    }
}

/// `friendRequestAgain`: "in 40 Minuten" within the hour, else "ab 18:30",
/// the minute rounded up so the time is never too early.
fn friend_request_again(wait: f64, now: chrono::DateTime<chrono::Utc>) -> String {
    let minutes = (wait / 60.0).ceil() as i64;
    if minutes < 60 {
        return auth::error_friend_request_declined_in(minutes);
    }
    let at = now + chrono::Duration::milliseconds((wait * 1000.0) as i64);
    let minute = 60_000;
    let ms = at.timestamp_millis();
    let up = chrono::DateTime::from_timestamp_millis((ms + minute - 1).div_euclid(minute) * minute)
        .unwrap_or(at);
    auth::error_friend_request_declined_from(&format_clock(up))
}

/// A wait of up to some days, rounded up so it is never too short: "in
/// 40 Minuten", "in 5 Stunden", "in 3 Tagen".
fn relative_wait(seconds: f64) -> String {
    use gelabber_i18n::intl::{Unit, format_relative};
    let up = |unit: f64| (seconds / unit).ceil() as i64;
    let (minutes, hours) = (up(60.0), up(3600.0));
    if minutes < 60 {
        format_relative(minutes, Unit::Minute)
    } else if hours < 24 {
        format_relative(hours, Unit::Hour)
    } else {
        format_relative(up(86_400.0), Unit::Day)
    }
}

/// `formatDate(at)`: the local day, "18. November 2026".
pub fn format_day(at: chrono::DateTime<chrono::Utc>) -> String {
    use chrono::{Datelike, Timelike};
    let at = at.with_timezone(&chrono::Local);
    let fields = gelabber_i18n::intl::DateTime {
        year: at.year(),
        month: at.month(),
        day: at.day(),
        weekday: at.weekday().num_days_from_monday(),
        hour: at.hour(),
        minute: at.minute(),
    };
    gelabber_i18n::intl::format_date(&fields, gelabber_i18n::intl::DateStyle::Long)
}

/// `OIDC_ERRORS`: why a provider sign-in came back without signing in
/// (the `?oidc_error=` of `/login`, `/register` and `/settings/security`).
pub const OIDC_ERRORS: [&str; 11] = [
    "cancelled",
    "expired",
    "failed",
    "email_unverified",
    "account_unverified",
    "identity_taken",
    "insecure_transport",
    "session_changed",
    "invitation_required",
    "invitation_invalid",
    "account_disabled",
];

/// `isOidcError`: the code when it is one of [`OIDC_ERRORS`].
pub fn oidc_error(value: Option<&str>) -> Option<&'static str> {
    let value = value?;
    OIDC_ERRORS.iter().copied().find(|code| *code == value)
}

/// `oidcErrorMessage`: the copy of an `oidc_error`, in the interface's
/// language. The operator's codes take the client's copy.
pub fn oidc_error_message(code: &str) -> &'static str {
    match code {
        "cancelled" => auth::oidc_error_cancelled(),
        "expired" => auth::oidc_error_expired(),
        "failed" => auth::oidc_error_failed(),
        "email_unverified" => error_message("oidc_email_unverified"),
        "account_unverified" => error_message("oidc_account_unverified"),
        "invitation_required" | "invitation_invalid" | "account_disabled" => {
            gelabber_client::error_message(code)
        }
        _ => error_message(code),
    }
}

/// An API failure reduced to what forms need: the error code (with the
/// client-only `network` and `timeout`), and the per-field codes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Failure {
    pub code: String,
    pub fields: BTreeMap<String, String>,
    /// Seconds a rate limit asks to wait.
    pub retry_after: Option<f64>,
    /// A server fault's reference (`ApiError::reference`, GEL-216).
    pub reference: Option<String>,
    /// Why a request got no answer, which the text names instead of the
    /// code's (GEL-540).
    pub network: Option<NetworkFault>,
    /// The server's mention limit a `too_many_mentions` names (GEL-154).
    pub limit: Option<u16>,
    /// Why the caller is banned, on a `banned` (GEL-118).
    pub ban_reason: Option<String>,
    /// The reason, end and contact of an `account_disabled` (GEL-176).
    pub disabled: Option<Measure>,
}

impl Failure {
    pub fn from_api(error: &ApiError) -> Self {
        match error {
            ApiError::Api {
                code,
                fields,
                retry_after,
                limit,
                ..
            } => Self {
                retry_after: *retry_after,
                limit: *limit,
                ban_reason: error.ban_reason().map(str::to_owned),
                disabled: error.disabled().cloned(),
                reference: error.reference().map(str::to_owned),
                code: if code.is_empty() {
                    "internal".into()
                } else {
                    code.clone()
                },
                fields: fields
                    .as_object()
                    .map(|o| {
                        o.iter()
                            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default(),
                network: None,
            },
            ApiError::Transport { fault, .. } => Self {
                code: error.code().into(),
                network: Some(*fault),
                ..Self::default()
            },
            ApiError::Decode(_) => Self {
                code: "internal".into(),
                ..Self::default()
            },
        }
    }
}

/// A form's inline errors (`useFormErrors`): one form-level line plus a
/// message per field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormErrors {
    pub form: Option<String>,
    pub fields: BTreeMap<String, String>,
    /// The field to move focus to once the errors render.
    pub focus: Option<String>,
    /// A rate limit's end (`useCooldown`): the submit button waits till then.
    pub cooldown_until: Option<std::time::Instant>,
    /// The reference the form line names, for its copy button (GEL-216).
    pub reference: Option<String>,
    /// The measure a refused sign-in names under the form line: the
    /// account is disabled (GEL-176).
    pub disabled: Option<Measure>,
}

impl FormErrors {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    /// `setFields`: client-side check results, in form order.
    pub fn set_fields(&mut self, fields: Vec<(&str, String)>) {
        self.focus = fields.first().map(|(f, _)| (*f).to_owned());
        self.form = (fields.len() > 1).then(|| auth::error_validation_failed().to_owned());
        self.reference = None;
        self.fields = fields.into_iter().map(|(f, m)| (f.to_owned(), m)).collect();
    }

    /// Whole seconds left of a rate limit; 0 once it is over.
    pub fn cooldown(&self) -> u64 {
        self.cooldown_until.map_or(0, |until| {
            let left = until.saturating_duration_since(std::time::Instant::now());
            left.as_secs() + u64::from(left.subsec_nanos() > 0)
        })
    }

    /// `fromError`; `order` lists the form's fields top to bottom, for focus.
    pub fn from_failure(&mut self, failure: &Failure, order: &[&str]) {
        if failure.code == "rate_limited"
            && let Some(wait) = failure.retry_after.filter(|w| *w > 0.0)
        {
            let seconds = wait.ceil() as u64;
            self.cooldown_until =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(seconds));
            self.form = Some(if seconds >= 120 {
                auth::form_rate_limited_minutes(seconds.div_ceil(60))
            } else {
                auth::form_rate_limited(seconds)
            });
            self.reference = None;
            self.disabled = None;
            self.fields.clear();
            self.focus = None;
            return;
        }
        let mut fields: BTreeMap<String, String> = failure
            .fields
            .iter()
            .map(|(f, code)| (f.clone(), field_message(f, code)))
            .collect();
        // Said at the field it is about, as a taken username is (GEL-269).
        if failure.code == "username_change_limit" {
            let message = failure_message(failure, chrono::Utc::now());
            fields.insert("username".into(), message);
        }
        self.reference = fields
            .is_empty()
            .then(|| shown_reference(failure).map(str::to_owned))
            .flatten();
        self.disabled = failure.disabled.clone().filter(|_| fields.is_empty());
        self.form = if fields.is_empty() {
            Some(failure_message(failure, chrono::Utc::now()))
        } else if fields.len() > 1 {
            Some(auth::error_validation_failed().to_owned())
        } else {
            None
        };
        self.focus = order
            .iter()
            .find(|f| fields.contains_key(**f))
            .map(|f| (*f).to_owned());
        self.fields = fields;
    }

    /// `clearField`: typing in a field drops its error and the form line.
    pub fn clear_field(&mut self, name: &str) {
        if self.fields.remove(name).is_some() || self.form.is_some() {
            self.form = None;
            self.reference = None;
            self.disabled = None;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.form.is_none() && self.fields.is_empty()
    }
}

/// `readLinkToken`: the 64-hex `token` of a mailed link's fragment.
pub fn link_token(fragment: &str) -> Option<String> {
    fragment_token(fragment, "token")
}

/// The 64-hex value of `name` in a location's fragment.
pub fn fragment_token(fragment: &str, name: &str) -> Option<String> {
    fragment
        .trim_start_matches('#')
        .split('&')
        .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
        .filter(|t| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn a_request_that_ran_out_of_time_is_not_a_lost_connection() {
        let now = chrono::Utc::now();
        let slow = Failure::from_api(&ApiError::timeout("search"));
        assert_eq!(slow.code, "timeout");
        assert_eq!(
            failure_message(&slow, now),
            "Der Server antwortet nicht. Bitte noch einmal versuchen."
        );
        let lost = Failure::from_api(&ApiError::network(
            gelabber_client::NetworkFault::Interrupted,
            "reset",
        ));
        assert_eq!(lost.code, "network");
    }

    #[test]
    fn email_rules() {
        assert_eq!(validate_email(""), Some("required"));
        assert_eq!(validate_email("a@b"), Some("invalid"));
        assert_eq!(validate_email("@b.de"), Some("invalid"));
        assert_eq!(validate_email("a@@b.de"), Some("invalid"));
        assert_eq!(validate_email("a@b.de."), Some("invalid"));
        assert_eq!(validate_email(" Lena@Example.test "), None);
        assert_eq!(
            field_message("email", "invalid"),
            "Das sieht nicht wie eine E-Mail-Adresse aus."
        );
        assert_eq!(
            field_message("password", "required"),
            "Passwort: Angabe fehlt."
        );
        assert_eq!(
            field_message("password", "too_short"),
            "Mindestens 8 Zeichen."
        );
        assert_eq!(field_message("name", "too_long"), "Name: zu lang.");
        // GEL-251: at registration, password change and reset.
        for field in ["password", "new_password"] {
            assert_eq!(
                field_message(field, "too_common"),
                "Dieses Passwort ist zu verbreitet. Wähle ein anderes."
            );
        }
        assert_eq!(
            field_message("age_confirmed", "required"),
            "Bestätige dein Alter, um ein Konto anzulegen."
        );
    }

    #[test]
    fn form_lines() {
        let mut errors = FormErrors::default();
        errors.set_fields(vec![("email", "x".into())]);
        assert_eq!(errors.form, None);
        errors.set_fields(vec![("email", "x".into()), ("password", "y".into())]);
        assert_eq!(
            errors.form.as_deref(),
            Some("Bitte die markierten Felder prüfen.")
        );
        errors.clear_field("email");
        assert_eq!(errors.form, None);
        let mut errors = FormErrors::default();
        errors.from_failure(
            &Failure {
                code: "invalid_credentials".into(),
                ..Failure::default()
            },
            &["email"],
        );
        assert_eq!(
            errors.form.as_deref(),
            Some("E-Mail oder Passwort ist falsch.")
        );
        assert_eq!(errors.cooldown(), 0);
        // useFormErrors: a rate limit with a known wait counts it down.
        errors.from_failure(
            &Failure {
                code: "rate_limited".into(),
                retry_after: Some(7.2),
                ..Failure::default()
            },
            &["email"],
        );
        assert_eq!(
            errors.form.as_deref(),
            Some("Zu viele Versuche. Bitte 8 Sekunden warten.")
        );
        assert_eq!(errors.cooldown(), 8);
        // Wrong two-factor codes block for a quarter of an hour.
        errors.from_failure(
            &Failure {
                code: "rate_limited".into(),
                retry_after: Some(900.0),
                ..Failure::default()
            },
            &["code"],
        );
        assert_eq!(
            errors.form.as_deref(),
            Some("Zu viele Versuche. Bitte 15 Minuten warten.")
        );
        // Without one, the generic line.
        let mut plain = FormErrors::default();
        plain.from_failure(
            &Failure {
                code: "rate_limited".into(),
                ..Failure::default()
            },
            &["email"],
        );
        assert_eq!(plain.cooldown(), 0);
        assert_eq!(
            plain.form.as_deref(),
            Some("Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen.")
        );
    }

    /// GEL-269: too many changes are said at the field, with the wait in
    /// the largest unit that fits, never too short.
    #[test]
    fn a_username_changed_too_often_says_when_it_goes_again() {
        for (wait, when) in [
            (Some(90.0), " Wieder möglich in 2 Minuten."),
            (Some(3600.0), " Wieder möglich in 1 Stunde."),
            (Some(2.0 * 86_400.0 + 1.0), " Wieder möglich in 3 Tagen."),
            (None, ""),
        ] {
            let mut errors = FormErrors::default();
            let failure = Failure {
                code: "username_change_limit".into(),
                retry_after: wait,
                ..Failure::default()
            };
            errors.from_failure(&failure, &["name", "username"]);
            let expected =
                format!("Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert.{when}");
            assert_eq!(errors.field("username"), Some(expected.as_str()));
            assert_eq!(errors.form, None);
            assert_eq!(errors.focus.as_deref(), Some("username"));
        }
    }

    #[test]
    fn role_rules_and_copy() {
        assert_eq!(validate_role_name("  ", &[]), Some("required"));
        assert_eq!(validate_role_name(&"x".repeat(33), &[]), Some("too_long"));
        assert_eq!(validate_role_name(&"ä".repeat(32), &[]), None);
        assert_eq!(validate_role_name("Mo\u{85}d", &[]), Some("invalid"));
        assert_eq!(validate_role_name("alle mitglieder", &[]), Some("taken"));
        assert_eq!(validate_role_name("OWNER", &[]), Some("taken"));
        assert_eq!(
            validate_role_name(" moderation ", &["Moderation"]),
            Some("taken")
        );
        assert_eq!(validate_role_name("Moderation", &["Stammgäste"]), None);
        assert_eq!(
            field_message("name", "taken"),
            "Diesen Namen hat schon eine Rolle."
        );
        assert_eq!(
            field_message("email", "taken"),
            "Diese E-Mail-Adresse ist schon registriert."
        );
        assert_eq!(
            field_message("roles", "too_many"),
            "Ein Server hat höchstens 50 Rollen."
        );
        assert_eq!(
            field_message("role_ids", "invalid"),
            "Eine Rolle wurde inzwischen gelöscht. Prüfe die Auswahl und speichere noch einmal."
        );
        {
            let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            assert_eq!(
                field_message("role_ids", "invalid"),
                "A role was deleted in the meantime. Check the selection and save again."
            );
        }
        assert_eq!(
            field_message("color", "invalid"),
            "Farbe: ungültige Angabe."
        );
        assert_eq!(
            field_message("permissions", "invalid"),
            "Rechte: ungültige Angabe."
        );
        assert_eq!(field_message("roles", "required"), "Rollen: Angabe fehlt.");
    }

    #[test]
    fn tokens() {
        let token = "ab".repeat(32);
        assert_eq!(link_token(&format!("#token={token}")), Some(token.clone()));
        assert_eq!(link_token("#token=xyz"), None);
        let ticket = format!("#ticket={token}");
        assert_eq!(fragment_token(&ticket, "ticket"), Some(token));
        assert_eq!(link_token(&ticket), None);
    }

    /// Every sign-in code has its own copy, and only the listed
    /// `oidc_error` codes are read from an address.
    #[test]
    fn sign_in_codes_have_copy() {
        for code in [
            "oidc_unavailable",
            "oidc_email_unverified",
            "oidc_account_unverified",
            "identity_taken",
            "password_required",
            "reauth_required",
            "oidc_wrong_origin",
            "session_changed",
        ] {
            assert_ne!(error_message(code), auth::error_internal(), "{code}");
        }
        for code in OIDC_ERRORS {
            assert_eq!(oidc_error(Some(code)), Some(code));
            assert_ne!(oidc_error_message(code), auth::error_internal(), "{code}");
        }
        assert_eq!(oidc_error(Some("registration_closed")), None);
        assert_eq!(oidc_error(None), None);
        assert_eq!(
            oidc_error_message("account_unverified"),
            auth::error_oidc_account_unverified()
        );
        assert_eq!(oidc_error_message("cancelled"), "Anmeldung abgebrochen.");
        assert_eq!(
            oidc_error_message("invitation_required"),
            "Zum Registrieren brauchst du eine Einladung."
        );
    }

    /// The operator's codes (auth/rules.test.ts): the form line, and the
    /// invitation field's own copy for `required` and `invalid`.
    #[test]
    fn operator_codes_have_copy() {
        assert_eq!(
            error_message("account_disabled"),
            "Dieses Konto ist gesperrt."
        );
        assert_eq!(
            error_message("server_blocked"),
            "Dieser Server wurde vom Betreiber gesperrt."
        );
        assert_eq!(
            error_message("invitation_required"),
            "Zum Registrieren brauchst du eine Einladung."
        );
        assert_eq!(
            error_message("invitation_invalid"),
            "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt."
        );
        assert_eq!(
            field_message("invitation", "required"),
            auth::error_invitation_required()
        );
        assert_eq!(
            field_message("invitation", "invalid"),
            auth::error_invitation_invalid()
        );
        assert_eq!(
            field_message("invitation", "too_long"),
            "Einladungscode: zu lang."
        );
        // A sign-in refused for a disabled account says so at the form.
        let mut errors = FormErrors::default();
        errors.from_failure(
            &Failure {
                code: "account_disabled".into(),
                ..Failure::default()
            },
            &["email", "password"],
        );
        assert_eq!(errors.form.as_deref(), Some("Dieses Konto ist gesperrt."));
    }

    /// The role hierarchy's refusals (GEL-317, GEL-319) say why, in both
    /// languages, in forms and in the client's own notices alike.
    #[test]
    fn role_hierarchy_codes_have_copy() {
        let cases = [
            (
                "role_hierarchy",
                "Das geht nur bei Rollen und Mitgliedern unter deiner höchsten Rolle.",
                "You can only do this for roles and members ranked below your highest role.",
            ),
            (
                "permission_not_held",
                "Du kannst nur Rechte vergeben, die du selbst hast.",
                "You can only grant permissions you hold yourself.",
            ),
            (
                "own_manage_server",
                "Du kannst dir „Server verwalten“ nicht selbst wegnehmen.",
                "You cannot take “Manage server” away from yourself.",
            ),
            (
                "administrator_owner_only",
                "Nur der Inhaber kann „Administrator“ vergeben oder wegnehmen.",
                "Only the owner can grant or take away “Administrator”.",
            ),
        ];
        for (locale, english) in [
            (gelabber_i18n::Locale::De, false),
            (gelabber_i18n::Locale::En, true),
        ] {
            let _locale = gelabber_i18n::on_this_thread(locale);
            for (code, de, en) in cases {
                let want = if english { en } else { de };
                assert_eq!(error_message(code), want, "{code}");
                assert_eq!(gelabber_client::error_message(code), want, "{code}");
                let toast = crate::toasts::error_text(&api(403, code, serde_json::json!({})));
                assert_eq!(toast.as_deref(), Some(want), "{code}");
            }
        }
    }

    /// The directory's refusals (auth/rules.test.ts): their copy, and a
    /// declined request names the day it may be asked again.
    #[test]
    fn join_request_codes_have_copy() {
        for code in [
            "join_request_required",
            "join_request_declined",
            "join_requests_full",
            "already_member",
        ] {
            assert_ne!(error_message(code), auth::error_internal(), "{code}");
        }
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-11T12:00:00Z")
            .expect("time")
            .with_timezone(&chrono::Utc);
        let declined = Failure {
            code: "join_request_declined".into(),
            retry_after: Some(7.0 * 24.0 * 3600.0),
            ..Failure::default()
        };
        let day = format_day(now + chrono::Duration::days(7));
        assert!(day.ends_with("November 2026"), "{day}");
        assert_eq!(
            failure_message(&declined, now),
            format!(
                "Deine Anfrage wurde nicht angenommen. Du kannst ab dem {day} wieder anfragen."
            )
        );
        // Without the wait it is the plain line.
        let plain = Failure {
            retry_after: None,
            ..declined
        };
        assert_eq!(
            failure_message(&plain, now),
            auth::error_join_request_declined()
        );
        let mut errors = FormErrors::default();
        errors.from_failure(
            &Failure {
                code: "join_requests_full".into(),
                ..Failure::default()
            },
            &["message"],
        );
        assert_eq!(
            errors.form.as_deref(),
            Some(auth::error_join_requests_full())
        );
    }

    /// Fields no form shows say what failed, never the API's name for the
    /// field; a label goes first, so a plural one reads as well (GEL-216,
    /// auth/rules.test.ts).
    /// GEL-265: minutes within the hour, else the time of day, never
    /// earlier than the cooldown ends.
    #[test]
    fn a_declined_friend_request_says_when_to_ask_again() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-11T17:29:20Z")
            .expect("time")
            .with_timezone(&chrono::Utc);
        let declined = |wait: Option<f64>| Failure {
            code: "friend_request_declined".into(),
            retry_after: wait,
            ..Failure::default()
        };
        assert_eq!(
            failure_message(&declined(Some(2400.0)), now),
            "Eine neue Freundschaftsanfrage geht in 40 Minuten wieder."
        );
        assert_eq!(
            failure_message(&declined(Some(30.0)), now),
            "Eine neue Freundschaftsanfrage geht in 1 Minute wieder."
        );
        // 60:30 later is 18:29:50 UTC: named as the minute after.
        let at = chrono::DateTime::parse_from_rfc3339("2026-11-11T18:30:00Z")
            .expect("time")
            .with_timezone(&chrono::Utc);
        assert_eq!(
            failure_message(&declined(Some(3630.0)), now),
            format!(
                "Eine neue Freundschaftsanfrage geht ab {} wieder.",
                format_clock(at)
            )
        );
        assert_eq!(
            failure_message(&declined(None), now),
            auth::error_friend_request_declined()
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            failure_message(&declined(Some(2400.0)), now),
            "You can send a new friend request in 40 minutes."
        );
        assert_eq!(
            field_message("code", "unknown"),
            "No account has this code. Check that it is right."
        );
    }

    #[test]
    fn field_messages_without_api_names() {
        let internal = [
            "Cursor", "Anzahl", "Count", "Nutzer", "User", "Eingabe", "Input",
        ];
        let mut said = Vec::new();
        for field in ["before", "after", "limit", "offset", "filter"] {
            let text = field_message(field, "invalid");
            assert_eq!(text, "Diese Liste konnte nicht geladen werden.", "{field}");
            said.push(text);
        }
        said.push(field_message("user_id", "required"));
        assert_eq!(said.last().unwrap(), "Diese Person wurde nicht gefunden.");
        for field in ["nonsense", "through", "page"] {
            let text = field_message(field, "invalid");
            assert_eq!(text, "Die Anfrage war ungültig.", "{field}");
            said.push(text);
        }
        assert_eq!(field_message("roles", "too_long"), "Rollen: zu lang.");
        assert_eq!(
            field_message("member_permissions", "required"),
            "Rechte: Angabe fehlt."
        );
        assert_eq!(field_message("name", "too_short"), "Name: zu kurz.");
        assert_eq!(
            field_message("color", "invalid"),
            "Farbe: ungültige Angabe."
        );
        // The fields forms show, by the words the forms use.
        assert_eq!(field_message("message", "too_long"), "Nachricht: zu lang.");
        assert_eq!(
            field_message("text", "invalid"),
            "Nachricht: ungültige Angabe."
        );
        assert_eq!(
            field_message("details", "invalid"),
            "Details: ungültige Angabe."
        );
        assert_eq!(
            field_message("reason", "invalid"),
            "Grund: ungültige Angabe."
        );
        assert_eq!(
            field_message("description", "required"),
            "Beschreibung: Angabe fehlt."
        );
        assert_eq!(
            field_message("language", "invalid"),
            "Sprache: ungültige Angabe."
        );
        assert_eq!(field_message("note", "too_long"), "Notiz: zu lang.");
        assert_eq!(
            field_message("expires_in_days", "invalid"),
            "Gültig: ungültige Angabe."
        );
        assert_eq!(
            field_message("max_uses", "invalid"),
            "Wie oft nutzbar: ungültige Angabe."
        );
        assert_eq!(
            field_message("expires_in_hours", "invalid"),
            "Läuft ab nach: ungültige Angabe."
        );
        // Pairs with a sentence of their own keep it.
        assert_eq!(
            field_message("password", "too_short"),
            "Mindestens 8 Zeichen."
        );
        assert_eq!(
            field_message("attachment_ids.1", "too_long"),
            "Das Bild hat zu viele Pixel (max. 16384 px pro Seite, 64 Megapixel)."
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let english = [
            (
                field_message("before", "invalid"),
                "This list could not be loaded.",
            ),
            (
                field_message("limit", "invalid"),
                "This list could not be loaded.",
            ),
            (
                field_message("user_id", "required"),
                "This person could not be found.",
            ),
            (
                field_message("nonsense", "invalid"),
                "The request was not valid.",
            ),
        ];
        for (text, expected) in &english {
            assert_eq!(text, expected);
            said.push(text.clone());
        }
        assert_eq!(field_message("roles", "too_long"), "Roles: too long.");
        assert_eq!(
            field_message("member_permissions", "required"),
            "Permissions: required."
        );
        assert_eq!(field_message("color", "invalid"), "Colour: not valid.");
        assert_eq!(
            field_message("max_uses", "invalid"),
            "How many uses: not valid."
        );
        for text in &said {
            assert!(!internal.iter().any(|word| text.contains(word)), "{text}");
        }
    }

    /// Codes the client knows a sentence for keep it in forms too, instead
    /// of the generic one.
    #[test]
    fn every_code_with_a_sentence_keeps_it() {
        for code in [
            "blocked",
            "dm_closed",
            "blocks_full",
            "gif_favourites_full",
            "scheduled_full",
            "pins_full",
            "forum_pins_full",
            "post_closed",
            "forum_tags_full",
            "bookmarks_full",
            "events_full",
            "owns_servers",
            "export_pending",
            "update_required",
            "account_deactivated",
            "user_deactivated",
            "peer_deleted",
        ] {
            assert_eq!(
                error_message(code),
                gelabber_client::error_message(code),
                "{code}"
            );
            assert_ne!(error_message(code), auth::error_internal(), "{code}");
        }
    }

    fn api(status: u16, code: &str, fields: serde_json::Value) -> ApiError {
        ApiError::Api {
            status,
            code: code.into(),
            message: String::new(),
            fields,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        }
    }

    /// GEL-154: a send or edit over the server's mention limit names the
    /// limit and is not offered again as it is; a name the server blocks
    /// has its sentence wherever a join says why it failed.
    #[test]
    fn the_spam_limits_say_why() {
        let now = chrono::Utc::now();
        let mut refused = api(422, "too_many_mentions", serde_json::json!({}));
        if let ApiError::Api { limit, .. } = &mut refused {
            *limit = Some(20);
        }
        let sent = send_failure(SendStage::Bind, &refused, false, now);
        assert_eq!(
            sent,
            SendFailure {
                text: "Dieser Server erlaubt höchstens 20 Erwähnungen pro Nachricht.".into(),
                retry: false,
            }
        );
        // The edit's toast says the same.
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            failure_message(&Failure::from_api(&refused), now),
            "This server allows at most 20 mentions per message."
        );
        // A refusal without its limit still says why.
        let plain = Failure::from_api(&api(422, "too_many_mentions", serde_json::json!({})));
        assert_eq!(
            failure_message(&plain, now),
            "This message has more mentions than this server allows."
        );
        let blocked = Failure::from_api(&api(403, "name_blocked", serde_json::json!({})));
        assert_eq!(
            failure_message(&blocked, now),
            "Your name is not allowed on this server."
        );
        assert_eq!(
            error_message("name_blocked"),
            gelabber_client::error_message("name_blocked")
        );
    }

    /// GEL-157: a join while the server pauses every way in, a direct
    /// message while a shared server pauses them, and a write during the
    /// waiting period each say why, here and in the client's table; a send
    /// into one's own request is not offered again, one during the wait is.
    #[test]
    fn raid_protection_says_why() {
        let now = chrono::Utc::now();
        for (code, text) in [
            (
                "joins_paused",
                "Dieser Server nimmt gerade keine neuen Mitglieder auf.",
            ),
            (
                "dms_paused",
                "Neue Direktnachrichten sind auf einem Server, den ihr teilt, gerade pausiert.",
            ),
            (
                "waiting_period",
                "Du kannst auf diesem Server bald schreiben.",
            ),
        ] {
            let failure = Failure::from_api(&api(403, code, serde_json::json!({})));
            assert_eq!(failure_message(&failure, now), text, "{code}");
            assert_eq!(
                error_message(code),
                gelabber_client::error_message(code),
                "{code}"
            );
        }
        let send = |code| {
            send_failure(
                SendStage::Bind,
                &api(403, code, serde_json::json!({})),
                false,
                now,
            )
        };
        assert!(!send("dms_paused").retry);
        assert!(send("waiting_period").retry);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            error_message("joins_paused"),
            "This server is not accepting new members right now."
        );
        assert_eq!(
            send("dms_paused").text,
            "New direct messages are paused right now in a server you share."
        );
    }

    fn with_id(mut error: ApiError, id: &str) -> ApiError {
        if let ApiError::Api { request_id, .. } = &mut error {
            *request_id = Some(Box::new(id.into()));
        }
        error
    }

    /// A server fault names its reference (auth/rules.test.ts); a fault
    /// with a sentence of its own keeps it, and so does one without an id.
    #[test]
    fn a_server_fault_names_its_reference() {
        let now = chrono::Utc::now();
        let fault = Failure::from_api(&with_id(
            api(500, "internal", serde_json::json!({})),
            "9f2c41d07ab3e815",
        ));
        assert_eq!(fault.reference.as_deref(), Some("9f2c41d07ab3e815"));
        assert_eq!(shown_reference(&fault), Some("9f2c41d07ab3e815"));
        assert_eq!(
            failure_message(&fault, now),
            "Auf dem Server ist etwas schiefgelaufen. Referenz: 9f2c41d07ab3e815"
        );
        {
            let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            assert_eq!(
                failure_message(&fault, now),
                "Something went wrong on the server. Reference: 9f2c41d07ab3e815"
            );
        }
        // An unknown 5xx code reads as the generic fault too.
        let odd = Failure::from_api(&with_id(api(503, "", serde_json::json!({})), "ab"));
        assert_eq!(shown_reference(&odd), Some("ab"));
        let without = Failure::from_api(&api(500, "internal", serde_json::json!({})));
        assert_eq!(shown_reference(&without), None);
        assert_eq!(failure_message(&without, now), auth::error_internal());
        // A 4xx never carries one, even if a body named it.
        let refused = Failure::from_api(&with_id(
            api(400, "bad_request", serde_json::json!({})),
            "0123456789abcdef",
        ));
        assert_eq!(refused.reference, None);
        assert_eq!(failure_message(&refused, now), auth::error_internal());
        for (status, code) in [
            (502, "upstream_unavailable"),
            (503, "upstream_quota"),
            (502, "oidc_unavailable"),
        ] {
            let own = Failure::from_api(&with_id(
                api(status, code, serde_json::json!({})),
                "0123456789abcdef",
            ));
            assert_eq!(own.reference.as_deref(), Some("0123456789abcdef"));
            assert_eq!(shown_reference(&own), None, "{code}");
            assert_eq!(failure_message(&own, now), error_message(code), "{code}");
        }
        // A form keeps the reference for its copy button, and only then.
        let mut errors = FormErrors::default();
        errors.from_failure(&fault, &["name"]);
        assert_eq!(errors.reference.as_deref(), Some("9f2c41d07ab3e815"));
        assert_eq!(
            errors.form.as_deref(),
            Some("Auf dem Server ist etwas schiefgelaufen. Referenz: 9f2c41d07ab3e815")
        );
        let mut fields = fault.clone();
        fields.fields.insert("name".into(), "too_long".into());
        errors.from_failure(&fields, &["name"]);
        assert_eq!(errors.reference, None);
        errors.from_failure(&fault, &["name"]);
        errors.set_fields(vec![("name", "x".into())]);
        assert_eq!(errors.reference, None);
    }

    /// `sendFailure` (messages/sendFailure.test.ts): the row's text and
    /// whether "Erneut senden" can help, one case per row of the table.
    #[test]
    fn a_failed_send_names_its_reason_and_whether_a_retry_helps() {
        use gelabber_client::store::SendStage::{Bind, Presign, Upload};
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let case = |error: &ApiError, gif: bool| {
            let failure = send_failure(Bind, error, gif, Utc::now());
            (failure.text, failure.retry)
        };
        use serde_json::json;
        assert_eq!(
            case(
                &api(422, "validation_failed", json!({ "gif": "invalid" })),
                true
            ),
            ("This GIF is no longer available.".into(), false)
        );
        assert_eq!(
            case(
                &api(422, "validation_failed", json!({ "gif": "unavailable" })),
                true
            ),
            ("GIFs are switched off on this instance.".into(), false)
        );
        let mut busy = api(429, "rate_limited", json!({}));
        assert_eq!(
            case(&busy, true),
            ("Too many GIFs. Wait a moment.".into(), true)
        );
        assert_eq!(
            case(&busy, false),
            ("Too many messages. Wait a moment.".into(), true)
        );
        if let ApiError::Api { retry_after, .. } = &mut busy {
            *retry_after = Some(41.2);
        }
        assert_eq!(
            case(&busy, true),
            ("Too many GIFs. Try again in 42 seconds.".into(), true)
        );
        assert_eq!(
            case(&api(403, "forbidden", json!({})), false),
            ("You can't send messages here.".into(), false)
        );
        assert_eq!(
            case(&api(404, "not_found", json!({})), false),
            (
                "This channel or conversation no longer exists, or you no longer have access to it."
                    .into(),
                false
            )
        );
        assert_eq!(
            case(
                &api(422, "validation_failed", json!({ "content": "too_long" })),
                false
            ),
            ("The message is too long.".into(), false)
        );
        assert_eq!(
            case(
                &api(422, "validation_failed", json!({ "reply_to": "invalid" })),
                false
            ),
            ("The request was not valid.".into(), false)
        );
        for code in [
            "dm_not_allowed",
            "message_request_limit",
            "message_request_pending",
            "blocked",
            "dm_closed",
            "server_blocked",
            "update_required",
        ] {
            assert_eq!(
                case(&api(403, code, json!({})), false),
                (error_message(code).to_owned(), false),
                "{code}"
            );
            assert_ne!(error_message(code), auth::error_internal(), "{code}");
        }
        for (status, code) in [
            (502, "upstream_unavailable"),
            (503, "upstream_quota"),
            (401, "unauthenticated"),
            (403, "csrf_invalid"),
        ] {
            assert_eq!(
                case(&with_id(api(status, code, json!({})), "ab"), true),
                (error_message(code).to_owned(), true),
                "{code}"
            );
        }
        assert_eq!(
            case(&api(409, "conflict", json!({})), false),
            ("Saving the message failed. (409 conflict)".into(), true)
        );
        // A server fault at the upload names its reference.
        let fault = with_id(api(500, "internal", json!({})), "9f2c41d07ab3e815");
        let upload = send_failure(Upload, &fault, false, Utc::now());
        assert_eq!(
            upload.text,
            "File upload failed. Reference: 9f2c41d07ab3e815"
        );
        assert!(upload.retry);
        let without = send_failure(Presign, &api(500, "internal", json!({})), false, Utc::now());
        assert_eq!(without.text, "Preparing the upload failed.");
        assert!(without.retry);
        let lost = send_failure(
            Upload,
            &ApiError::network(gelabber_client::NetworkFault::Interrupted, "reset"),
            false,
            Utc::now(),
        );
        assert_eq!(lost.text, "File upload failed.");
        assert!(lost.retry);
    }

    /// GEL-318: what a message request refuses, in words, with no retry.
    #[test]
    fn a_refused_request_message_names_what_a_request_takes() {
        use gelabber_client::store::SendStage::Bind;
        use serde_json::json;
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let case = |status: u16, code: &str, fields: serde_json::Value| {
            let failure = send_failure(Bind, &api(status, code, fields), false, Utc::now());
            (failure.text, failure.retry)
        };
        for (fields, text) in [
            (
                json!({ "content": "request_link" }),
                "In einer Nachrichtenanfrage gehen keine Links. Erst wenn sie angenommen ist.",
            ),
            (
                json!({ "content": "request_mention" }),
                "In einer Nachrichtenanfrage gehen keine Erwähnungen.",
            ),
            (
                json!({ "gif": "request_text_only" }),
                "In einer Nachrichtenanfrage geht nur Text, keine Dateien oder GIFs.",
            ),
            (
                json!({ "attachment_ids": "request_text_only" }),
                "In einer Nachrichtenanfrage geht nur Text, keine Dateien oder GIFs.",
            ),
        ] {
            assert_eq!(
                case(422, "validation_failed", fields.clone()),
                (text.to_owned(), false),
                "{fields}"
            );
        }
        assert_eq!(
            case(409, "message_request_limit", json!({})),
            (
                "Mehr Nachrichten gehen erst, wenn die Anfrage angenommen ist.".to_owned(),
                false
            )
        );
    }

    #[test]
    fn a_failed_send_reads_in_german() {
        use gelabber_client::store::SendStage::{Bind, Upload};
        use serde_json::json;
        assert_eq!(
            send_failure(
                Bind,
                &api(422, "validation_failed", json!({ "gif": "invalid" })),
                true,
                Utc::now()
            )
            .text,
            "Dieses GIF ist nicht mehr verfügbar."
        );
        let mut busy = api(429, "rate_limited", json!({}));
        if let ApiError::Api { retry_after, .. } = &mut busy {
            *retry_after = Some(1.0);
        }
        assert_eq!(
            send_failure(Bind, &busy, false, Utc::now()).text,
            "Zu viele Nachrichten. Versuch es in 1 Sekunde noch mal."
        );
        assert_eq!(
            send_failure(Bind, &api(404, "not_found", json!({})), false, Utc::now()).text,
            "Diesen Kanal oder diese Unterhaltung gibt es nicht mehr, oder du hast keinen Zugriff mehr."
        );
        assert_eq!(
            send_failure(
                Bind,
                &api(422, "validation_failed", json!({ "content": "too_long" })),
                false,
                Utc::now()
            )
            .text,
            "Die Nachricht ist zu lang."
        );
        assert_eq!(
            send_failure(
                Upload,
                &with_id(api(500, "internal", json!({})), "9f2c41d07ab3e815"),
                false,
                Utc::now()
            )
            .text,
            "Dateiübertragung fehlgeschlagen. Referenz: 9f2c41d07ab3e815"
        );
    }

    fn limited(
        code: &str,
        scope: Option<gelabber_client::LimitScope>,
        wait: Option<f64>,
    ) -> ApiError {
        let mut error = api(429, code, serde_json::json!({}));
        if let ApiError::Api {
            retry_after,
            scope: named,
            ..
        } = &mut error
        {
            *retry_after = wait;
            *named = scope;
        }
        error
    }

    /// The hourly upload limit names the local time it lets uploads
    /// through again, counted from when the refusal came back; the daily
    /// quota names the next UTC midnight in local time (GEL-227).
    #[test]
    fn an_upload_limit_names_the_time_it_lifts() {
        use gelabber_client::store::SendStage::{Bind, Presign};
        let at: chrono::DateTime<Utc> = "2026-12-10T22:15:30Z".parse().unwrap();
        let clock = crate::screens::chat::time::format_clock;
        let hour = limited(
            "rate_limited",
            Some(gelabber_client::LimitScope::Uploads),
            Some(1800.0),
        );
        let failure = send_failure(Presign, &hour, false, at);
        assert_eq!(
            failure.text,
            format!(
                "Upload-Limit erreicht. Versuch es um {} noch mal.",
                clock("2026-12-10T22:45:30Z".parse().unwrap())
            )
        );
        assert!(failure.retry, "the limit passes");
        let no_wait = send_failure(
            Presign,
            &limited(
                "rate_limited",
                Some(gelabber_client::LimitScope::Uploads),
                None,
            ),
            false,
            at,
        );
        assert_eq!(
            no_wait.text,
            "Upload-Limit erreicht. Versuch es später noch mal."
        );
        assert!(no_wait.retry);
        // Another limit keeps its own words, in seconds.
        let messages = send_failure(Bind, &limited("rate_limited", None, Some(5.0)), false, at);
        assert_eq!(
            messages.text,
            "Zu viele Nachrichten. Versuch es in 5 Sekunden noch mal."
        );
        let quota = send_failure(Presign, &limited("quota_exceeded", None, None), false, at);
        let midnight = clock("2026-12-11T00:00:00Z".parse().unwrap());
        assert_eq!(
            quota.text,
            format!("Tageslimit für Uploads erreicht. Es wird um {midnight} zurückgesetzt.")
        );
        assert!(!quota.retry, "the same upload fails until midnight UTC");
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            send_failure(Presign, &hour, false, at).text,
            format!(
                "Upload limit reached. Try again at {}.",
                clock("2026-12-10T22:45:30Z".parse().unwrap())
            )
        );
        assert_eq!(
            send_failure(Presign, &limited("quota_exceeded", None, None), false, at).text,
            format!("Daily upload limit reached. It resets at {midnight}.")
        );
    }

    #[test]
    fn the_quota_day_ends_at_utc_midnight() {
        let at = |s: &str| s.parse::<chrono::DateTime<Utc>>().unwrap();
        assert_eq!(
            next_utc_midnight(at("2026-12-10T00:00:00Z")),
            at("2026-12-11T00:00:00Z")
        );
        assert_eq!(
            next_utc_midnight(at("2026-12-31T23:59:59Z")),
            at("2027-01-01T00:00:00Z")
        );
    }

    #[test]
    fn quota_sizes_read_in_whole_units_below_a_gigabyte() {
        const MIB: u64 = 1024 * 1024;
        assert_eq!(format_quota_bytes(0), "0 MB");
        assert_eq!(format_quota_bytes(1), "1 KB");
        assert_eq!(format_quota_bytes(12 * 1024 + 100), "12 KB");
        assert_eq!(format_quota_bytes(320 * MIB + 1000), "320 MB");
        assert_eq!(format_quota_bytes(1024 * MIB), "1 GB");
        assert_eq!(format_quota_bytes(1536 * MIB), "1,5 GB");
        assert_eq!(format_quota_bytes(1600 * MIB), "1,6 GB");
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(format_quota_bytes(1536 * MIB), "1.5 GB");
        assert_eq!(format_quota_bytes(2000 * 1024 * MIB), "2000 GB");
    }

    #[test]
    fn the_quota_line_names_use_limit_and_reset() {
        const MIB: u64 = 1024 * 1024;
        let resets_at: chrono::DateTime<Utc> = "2026-12-11T00:00:00Z".parse().unwrap();
        let time = crate::screens::chat::time::format_clock(resets_at);
        let mut quota = gelabber_client::UploadQuota {
            used: 320 * MIB,
            limit: Some(1024 * MIB),
            resets_at,
            file_max: 25 * MIB,
            message_max: 100 * MIB,
        };
        assert_eq!(
            upload_quota_line(&quota),
            format!("Heute hochgeladen: 320 MB von 1 GB, wird um {time} zurückgesetzt")
        );
        {
            let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            assert_eq!(
                upload_quota_line(&quota),
                format!("Uploaded today: 320 MB of 1 GB, resets at {time}")
            );
        }
        quota.limit = None;
        assert_eq!(
            upload_quota_line(&quota),
            "Heute hochgeladen: 320 MB. Kein Tageslimit."
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            upload_quota_line(&quota),
            "Uploaded today: 320 MB. No daily limit."
        );
    }

    /// Uploads the bind turned down go up again only where they were lost;
    /// a file the server refused itself would be refused again.
    #[test]
    fn a_refused_file_is_not_offered_again() {
        use serde_json::json;
        assert!(upload_retry_helps(&api(
            422,
            "validation_failed",
            json!({ "attachment_ids": "invalid" })
        )));
        assert!(upload_retry_helps(&api(
            422,
            "validation_failed",
            json!({ "size": "invalid" })
        )));
        assert!(!upload_retry_helps(&api(
            422,
            "validation_failed",
            json!({ "attachment_ids.0": "mismatch" })
        )));
        assert!(!upload_retry_helps(&api(
            422,
            "validation_failed",
            json!({ "attachment_ids": "invalid", "attachment_ids.12": "too_long" })
        )));
    }
}
