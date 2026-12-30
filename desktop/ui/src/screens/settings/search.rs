//! What the settings' own search and the quick switcher find (GEL-200):
//! every page, every section and every single setting, by its name and its
//! keywords in both languages; the name shows in the interface's. A
//! setting's `name` is what its row or heading says, which is how an address
//! such as `/settings/media#output` finds it there (section.rs).

use egui::Context;
use gelabber_i18n::{
    Text, account, auth, in_every_language, language, notifications, settings as texts,
    settings_search as keywords, themes, voice,
};

use super::pages::Page;
use super::section;
use crate::app::{AppCtx, Location};
use crate::platform::{autostart, desktop_info, log, update};
use crate::screens::shell::overlays::picker::match_score;
use crate::shortcuts::CallAction;
use crate::widgets::page_nav::PageHit;

/// Where a setting exists: what the system or the running app offers.
type When = fn(&Context, &AppCtx) -> bool;

/// A section or a setting with an address of its own.
#[derive(Debug)]
pub(crate) struct Setting {
    pub page: Page,
    /// What follows the `#`.
    pub key: &'static str,
    pub name: Text,
    keywords: Option<Text>,
    /// The folded part it is in.
    pub within: Option<&'static str>,
    when: Option<When>,
}

const fn at(page: Page, key: &'static str, name: Text) -> Setting {
    Setting {
        page,
        key,
        name,
        keywords: None,
        within: None,
        when: None,
    }
}

impl Setting {
    const fn or(mut self, keywords: Text) -> Self {
        self.keywords = Some(keywords);
        self
    }

    const fn within(mut self, key: &'static str) -> Self {
        self.within = Some(key);
        self
    }

    const fn when(mut self, when: When) -> Self {
        self.when = Some(when);
        self
    }

    pub(super) fn href(&self) -> String {
        href(self.page, self.key)
    }

    /// Whether every system and every state of the app has it.
    #[cfg(test)]
    pub(super) fn always(&self) -> bool {
        self.when.is_none()
    }
}

fn tags(_: &Context, app: &AppCtx) -> bool {
    super::card_editor::tag_choices(app).is_some()
}

fn programs(_: &Context, app: &AppCtx) -> bool {
    app.call.with_state(|s| s.devices.program_volumes.is_some())
}

fn raw_microphone(_: &Context, app: &AppCtx) -> bool {
    app.call.with_state(|s| s.devices.raw_inputs.is_some())
}

fn ptt(ctx: &Context, app: &AppCtx) -> bool {
    let wanted = super::prefs::get(ctx).voice_input == "ptt";
    app.call.with_state(|s| s.rights).push_to_talk(wanted)
}

/// The microphone opens from a level on, not by a key and not always.
fn gated(ctx: &Context, app: &AppCtx) -> bool {
    !ptt(ctx, app) && super::prefs::get(ctx).processing_mode != "original"
}

fn live_sound(ctx: &Context, _: &AppCtx) -> bool {
    super::prefs::get(ctx).source_audio_share != "off"
}

fn updates(ctx: &Context, _: &AppCtx) -> bool {
    update::setup_view(ctx).is_some()
}

fn starts(ctx: &Context, _: &AppCtx) -> bool {
    desktop_info(ctx).is_some() && autostart::supported()
}

fn tray(ctx: &Context, _: &AppCtx) -> bool {
    desktop_info(ctx).is_some_and(|info| info.tray)
}

fn draws(ctx: &Context, _: &AppCtx) -> bool {
    desktop_info(ctx).is_some()
}

fn logs(ctx: &Context, _: &AppCtx) -> bool {
    log::of(ctx).is_some()
}

/// The settings of each page in its order.
pub(crate) static SETTINGS: &[Setting] = &[
    at(Page::Profile, "picture", texts::profile_picture).or(keywords::profile_picture),
    at(Page::Profile, "banner", texts::card_banner),
    at(Page::Profile, "name", texts::profile_name).or(keywords::profile_name),
    at(Page::Profile, "pronouns", texts::card_pronouns),
    at(Page::Profile, "status", texts::card_status).or(keywords::profile_status),
    at(Page::Profile, "bio", texts::card_bio).or(keywords::profile_bio),
    at(Page::Profile, "username", auth::field_label_username).or(keywords::profile_username),
    at(Page::Profile, "look", texts::card_look).or(keywords::profile_look),
    at(Page::Profile, "decoration", texts::card_decoration).within("look"),
    at(Page::Profile, "frame", texts::card_frame).within("look"),
    at(Page::Profile, "effect", texts::card_effect).within("look"),
    at(Page::Profile, "banner-color", texts::card_banner_color).within("look"),
    at(Page::Profile, "accent", texts::card_accent_color).within("look"),
    at(Page::Profile, "tint", texts::card_tint).within("look"),
    at(Page::Profile, "font", texts::card_name_font).within("look"),
    at(Page::Profile, "name-color", texts::card_name_color).within("look"),
    at(Page::Profile, "tag", texts::card_tag_title)
        .within("look")
        .when(tags),
    at(Page::Security, "email", texts::security_email_label).or(keywords::security_email),
    at(Page::Security, "password", texts::security_sign_in_password)
        .or(keywords::security_password),
    at(Page::Security, "passkeys", texts::security_passkeys).or(keywords::security_passkeys),
    at(Page::Security, "two-factor", texts::security_two_factor).or(keywords::security_two_factor),
    at(Page::Security, "uploads", texts::upload_quota_title).or(keywords::security_uploads),
    at(Page::Security, "export", account::export_title).or(keywords::security_export),
    at(Page::Security, "deactivate", account::deactivate_title).or(keywords::security_deactivate),
    at(Page::Security, "delete-account", account::delete_title)
        .or(keywords::security_delete_account),
    at(Page::Devices, "approve", texts::security_device_approve_row).or(keywords::devices_approve),
    at(Page::Privacy, "requests", texts::privacy_requests_title),
    at(
        Page::Privacy,
        "message-requests",
        texts::privacy_requests_messages,
    ),
    at(
        Page::Privacy,
        "friend-requests",
        texts::privacy_requests_friends,
    ),
    at(
        Page::Privacy,
        "card-friends-only",
        texts::privacy_card_friends_only,
    ),
    at(Page::Privacy, "blocked", texts::privacy_blocked_title).or(keywords::blocked),
    at(
        Page::Privacy,
        "trusted-domains",
        texts::privacy_trusted_title,
    )
    .or(keywords::privacy_trusted_domains),
    at(
        Page::Privacy,
        "lock-screen",
        notifications::privacy_hide_content,
    )
    .or(keywords::notifications_lock_screen),
    at(
        Page::Notifications,
        "system",
        notifications::alerts_desktop_app,
    )
    .or(keywords::notifications_messages),
    at(Page::Notifications, "sound", notifications::alerts_sound).or(keywords::notifications_sound),
    at(
        Page::Notifications,
        "servers-messages",
        notifications::kind_server,
    ),
    at(Page::Notifications, "dms", notifications::kind_dm),
    at(Page::Notifications, "requests", notifications::kind_request),
    at(Page::Notifications, "voice", notifications::kind_voice),
    at(
        Page::Notifications,
        "reactions",
        notifications::reactions_title,
    )
    .or(keywords::notifications_reactions),
    at(
        Page::Notifications,
        "live-notices",
        notifications::live_notices,
    )
    .or(keywords::notifications_live),
    at(Page::Notifications, "popup", notifications::alerts_toasts)
        .or(keywords::notifications_popup),
    at(
        Page::Notifications,
        "voice-chat",
        notifications::alerts_voice_chat,
    ),
    at(
        Page::Notifications,
        "open-sound",
        notifications::alerts_open_sound,
    ),
    at(
        Page::Notifications,
        "unread-dot",
        notifications::alerts_unread_dot,
    )
    .or(keywords::notifications_unread),
    at(Page::Notifications, "flash", notifications::alerts_flash),
    at(Page::Notifications, "servers", notifications::servers_title)
        .or(keywords::notifications_servers),
    at(Page::Sounds, "call-sounds", texts::media_output_call_sounds),
    at(
        Page::Sounds,
        "volume",
        texts::media_output_call_sound_volume,
    ),
    at(Page::Media, "input", texts::media_input_microphone).or(keywords::audio_input),
    at(Page::Media, "output", texts::media_output_speaker).or(keywords::audio_output),
    at(Page::Media, "camera", texts::media_camera_title).or(keywords::video_camera),
    at(Page::Media, "voice-input", texts::media_ptt_send).or(keywords::audio_push_to_talk),
    at(Page::Media, "push-to-talk", texts::media_ptt_key).when(ptt),
    at(Page::Media, "release-delay", texts::media_ptt_release_delay).when(ptt),
    at(Page::Media, "sensitivity", texts::media_gate_title)
        .or(keywords::audio_sensitivity)
        .when(gated),
    at(Page::Media, "noise-filter", texts::media_input_filter).or(keywords::audio_noise_filter),
    at(Page::Media, "input-gain", texts::media_input_gain),
    at(Page::Media, "call-volume", texts::media_output_calls).or(keywords::audio_volume),
    at(Page::Media, "live-volume", texts::media_output_live_sound),
    at(Page::Media, "ducking", texts::media_output_ducking),
    at(Page::Media, "programs", texts::media_output_programs)
        .or(keywords::audio_programs)
        .when(programs),
    at(Page::Media, "spatial", texts::media_output_spatial),
    at(Page::Media, "background", texts::media_camera_background).or(keywords::video_background),
    at(Page::Media, "camera-preview", texts::media_camera_ask_first),
    at(Page::Media, "live", texts::media_live_title).or(keywords::video_live),
    at(Page::Media, "auto-watch", texts::media_live_auto_watch),
    at(Page::Media, "live-float", texts::media_output_live_float),
    at(Page::Media, "keep-sharp", texts::media_live_weak).or(keywords::video_keep_sharp),
    at(Page::Media, "live-preview", voice::live_preview),
    at(Page::Media, "share-sound", texts::media_live_share_sound),
    at(Page::Media, "sound-from", texts::media_live_sound_from).when(live_sound),
    at(Page::Media, "video-quality", texts::media_quality_title).or(keywords::video_quality),
    at(Page::Media, "camera-quality", texts::media_camera_quality).within("video-quality"),
    at(Page::Media, "live-quality", texts::media_live_quality).within("video-quality"),
    at(Page::Media, "economy", texts::media_upload_economy)
        .or(keywords::video_economy)
        .within("video-quality"),
    at(Page::Media, "video-limit", texts::media_upload_video_limit)
        .or(keywords::video_limit)
        .within("video-quality"),
    at(Page::Media, "voice-processing", texts::media_advanced_title)
        .or(keywords::audio_voice_processing),
    at(Page::Media, "echo", texts::media_advanced_echo).within("voice-processing"),
    at(
        Page::Media,
        "system-echo",
        texts::media_advanced_system_echo,
    )
    .within("voice-processing")
    .when(raw_microphone),
    at(Page::Media, "even-volume", texts::media_advanced_auto_gain).within("voice-processing"),
    at(Page::Media, "troubleshooting", texts::media_trouble_title)
        .or(keywords::media_troubleshooting),
    at(Page::Media, "picture-stats", voice::stats_label).within("troubleshooting"),
    at(Page::Media, "software-video", texts::media_trouble_software).within("troubleshooting"),
    at(Page::Media, "codec", texts::media_trouble_codec)
        .or(keywords::video_codec)
        .within("troubleshooting"),
    at(Page::Media, "webrtc-filter", texts::media_mode_browser)
        .or(keywords::media_simple_filters)
        .within("troubleshooting"),
    at(Page::Media, "reset", texts::media_trouble_reset)
        .or(keywords::media_reset)
        .within("troubleshooting"),
    at(
        Page::Appearance,
        "color-scheme",
        texts::appearance_color_scheme,
    )
    .or(keywords::appearance_color_scheme),
    at(Page::Appearance, "text-size", texts::appearance_text_size)
        .or(keywords::appearance_text_size),
    at(
        Page::Appearance,
        "message-scale",
        texts::appearance_message_scale,
    ),
    at(
        Page::Appearance,
        "message-display",
        texts::appearance_message_display,
    )
    .or(keywords::appearance_message_display),
    at(Page::Appearance, "density", texts::appearance_density).or(keywords::appearance_density),
    at(
        Page::Appearance,
        "participant-names",
        texts::appearance_participant_names,
    ),
    at(Page::Appearance, "dm-preview", texts::appearance_dm_preview),
    at(Page::Appearance, "motion", texts::appearance_reduced_motion)
        .or(keywords::appearance_motion),
    at(Page::Appearance, "messages", texts::appearance_messages),
    at(Page::Appearance, "gifs", texts::appearance_autoplay_gifs).or(keywords::appearance_gifs),
    at(
        Page::Appearance,
        "link-previews",
        texts::appearance_link_previews,
    ),
    at(
        Page::Appearance,
        "reactions",
        texts::appearance_show_reactions,
    ),
    at(Page::Appearance, "emoticons", texts::chat_emoticons).or(keywords::chat_emoticons),
    at(Page::Appearance, "spoilers", texts::chat_spoilers),
    at(Page::Appearance, "typing", texts::chat_typing_style),
    at(
        Page::Appearance,
        "appearance-advanced",
        texts::area_advanced_label,
    ),
    at(Page::Appearance, "saturation", texts::appearance_saturation).within("appearance-advanced"),
    at(Page::Appearance, "device-theme", themes::device_label).within("appearance-advanced"),
    at(
        Page::Appearance,
        "server-accents",
        themes::server_accents_label,
    )
    .within("appearance-advanced"),
    at(Page::Appearance, "app-icon", texts::appearance_app_icon)
        .or(keywords::appearance_app_icon)
        .within("appearance-advanced"),
    at(Page::Shortcuts, "push-to-talk", push_to_talk).or(keywords::audio_push_to_talk),
    at(Page::App, "updates", texts::app_updates_title)
        .or(keywords::app_updates)
        .when(updates),
    at(Page::App, "autostart", texts::app_autostart)
        .or(keywords::app_autostart)
        .when(starts),
    at(Page::App, "close-to-tray", texts::app_close_to_tray)
        .or(keywords::app_tray)
        .when(tray),
    at(Page::App, "language", language::choice).or(keywords::appearance_language),
    at(Page::App, "time-format", language::time_label).or(keywords::app_time_format),
    at(Page::App, "support", texts::app_support).or(keywords::app_support),
    at(Page::App, "about", texts::area_about_label).or(keywords::about),
    at(Page::App, "advanced", texts::area_advanced_label).when(advanced),
    at(Page::App, "software-render", texts::app_software_render)
        .or(keywords::app_software_render)
        .within("advanced")
        .when(draws),
    at(Page::App, "log", texts::app_log_title)
        .or(keywords::app_log)
        .within("advanced")
        .when(logs),
    at(Page::App, "verbose-log", texts::app_log_verbose)
        .within("advanced")
        .when(logs),
];

/// The row on the shortcuts' page has its action's name.
fn push_to_talk() -> &'static str {
    CallAction::PushToTalk.label()
}

fn advanced(ctx: &Context, _: &AppCtx) -> bool {
    super::desktop_app::has_advanced(ctx)
}

/// The setting an address names.
pub(super) fn setting(page: Page, key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.page == page && s.key == key)
}

/// The address of the setting `key` on `page`.
pub(crate) fn href(page: Page, key: &str) -> String {
    debug_assert!(setting(page, key).is_some(), "no setting #{key}");
    format!("{}#{key}", page.href())
}

/// A page or a setting that can be opened here.
pub(crate) struct Found {
    pub href: String,
    pub label: &'static str,
    /// The page of a setting, none for a page.
    pub page: Option<&'static str>,
    /// The name in both languages.
    pub names: [&'static str; 2],
    /// The keywords of both languages.
    pub keywords: Vec<&'static str>,
}

/// The keywords, which are separated by commas.
fn words(keywords: Option<Text>) -> Vec<&'static str> {
    let lists = keywords.map(in_every_language).into_iter().flatten();
    lists.flat_map(|list| list.split(", ")).collect()
}

/// The pages, each followed by its settings.
pub(crate) fn found(ctx: &Context, app: &AppCtx) -> Vec<Found> {
    found_in(
        |page| super::listed(ctx, app, page),
        |setting| setting.when.is_none_or(|when| when(ctx, app)),
    )
}

pub(crate) fn found_in(
    listed: impl Fn(Page) -> bool,
    exists: impl Fn(&Setting) -> bool,
) -> Vec<Found> {
    let mut out = Vec::new();
    for page in Page::ALL.into_iter().filter(|page| listed(*page)) {
        let (label, keywords) = page.texts();
        out.push(Found {
            href: page.href(),
            label: label(),
            page: None,
            names: in_every_language(label),
            keywords: words(Some(keywords)),
        });
        let settings = SETTINGS.iter().filter(|s| s.page == page && exists(s));
        out.extend(settings.map(|s| Found {
            href: s.href(),
            label: (s.name)(),
            page: Some(label()),
            names: in_every_language(s.name),
            keywords: words(s.keywords),
        }));
    }
    out
}

/// How well `query` fits: by a word's start before its middle, then by the
/// name before a keyword. A page goes first by its name and last by a
/// keyword, which its settings answer better. Letters strewn over a word do
/// not count.
fn rank(found: &Found, query: &str) -> Option<u8> {
    let best = |words: &[&str]| {
        let scores = words.iter().filter_map(|word| match_score(query, word));
        scores.filter(|score| *score > 1).max()
    };
    let page = found.page.is_none();
    let by_name = best(&found.names).map(|score| 4 * score + 2 + u8::from(page));
    by_name.max(best(&found.keywords).map(|score| 4 * score + u8::from(!page)))
}

/// What the search over the list shows for `query`, the best first.
pub(super) fn hits(ctx: &Context, app: &AppCtx, query: &str) -> Vec<PageHit> {
    let mut hits: Vec<(u8, Found)> = found(ctx, app)
        .into_iter()
        .filter_map(|found| Some((rank(&found, query)?, found)))
        .collect();
    hits.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    hits.into_iter()
        .map(|(_, found)| PageHit {
            label: found.label.to_owned(),
            detail: found.page.unwrap_or_default().to_owned(),
            to: found.href,
        })
        .collect()
}

/// Opens the address of a hit, after asking where changes would be lost.
pub(crate) fn open(ctx: &Context, app: &mut AppCtx, href: &str) {
    // Already there: the setting is shown there again.
    if *app.nav.location() == Location::parse(href) {
        section::again(ctx);
    }
    super::go(ctx, app, href);
}
