//! "Privatsphäre": who may send the account requests (GEL-320) and who sees
//! its whole profile (GEL-102), whom it blocks, the domains whose links open
//! without a question (GEL-161), and whether notifications say what was
//! written.

use egui::Ui;
use gelabber_client::{FriendRequestsFrom, NotificationPrivacy, PrivacyPatch, SET_PRIVACY};
use gelabber_i18n::{common, notifications, settings as texts};

use super::controls::{self, Named, RowButton};
use super::notifications::{Part, State as Notices};
use super::{op_pending, prefs, settled};
use crate::app::AppCtx;

#[derive(Default)]
pub struct State {
    saving: bool,
    /// The last save failed: its note shows under the group.
    failed: bool,
    notices: Notices,
}

pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    requests(ui, app, s);
    controls::group_legend(ui, texts::privacy_blocked_title());
    crate::screens::shell::blocks::list(ui, app);
    controls::group_gap(ui);
    trusted(ui);
    controls::group_gap(ui);
    messages(ui, app, &mut s.notices);
}

/// The account's settings, each saved at once.
fn requests(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if s.saving
        && let Some(result) = settled(app, SET_PRIVACY)
    {
        s.saving = false;
        s.failed = result.is_err();
    }
    // Unknown until read.
    let Some(stored) = app.client.with_state(|st| st.privacy) else {
        return;
    };
    let busy = s.saving || op_pending(app, SET_PRIVACY);
    let mut patch = PrivacyPatch::default();
    controls::group_legend(ui, texts::privacy_requests_title());
    let mut messages = stored.message_requests;
    let named = Named::new(texts::privacy_requests_messages())
        .hint(texts::privacy_requests_messages_hint());
    if controls::switch_row(ui, "message-requests", named, &mut messages, busy) {
        patch.message_requests = Some(messages);
    }
    let options: Vec<(String, String)> = FriendRequestsFrom::ALL
        .iter()
        .map(|from| (key(*from).to_owned(), label(*from).to_owned()))
        .collect();
    let mut chosen = key(stored.friend_requests).to_owned();
    let name = texts::privacy_requests_friends();
    if controls::select_row(ui, "friend-requests", name, &options, &mut chosen) && !busy {
        patch.friend_requests = FriendRequestsFrom::ALL
            .into_iter()
            .find(|from| key(*from) == chosen);
    }
    let mut friends_only = stored.card_friends_only;
    let named =
        Named::new(texts::privacy_card_friends_only()).tip(texts::privacy_card_friends_only_hint());
    if controls::switch_row(ui, "card-friends-only", named, &mut friends_only, busy) {
        patch.card_friends_only = Some(friends_only);
    }
    if patch != PrivacyPatch::default() {
        s.saving = true;
        s.failed = false;
        app.client.set_privacy(patch);
    }
    if s.failed {
        let id = "gelabber-privacy-requests-failed";
        controls::failed(ui, id, texts::privacy_requests_failed());
    }
    controls::group_gap(ui);
}

fn key(from: FriendRequestsFrom) -> &'static str {
    match from {
        FriendRequestsFrom::Everyone => "everyone",
        FriendRequestsFrom::Servers => "servers",
        FriendRequestsFrom::Code => "code",
        FriendRequestsFrom::None => "none",
    }
}

fn label(from: FriendRequestsFrom) -> &'static str {
    match from {
        FriendRequestsFrom::Everyone => texts::privacy_requests_friends_everyone(),
        FriendRequestsFrom::Servers => texts::privacy_requests_friends_servers(),
        FriendRequestsFrom::Code => texts::privacy_requests_friends_code(),
        FriendRequestsFrom::None => texts::privacy_requests_friends_none(),
    }
}

fn trusted(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    controls::group_legend(ui, texts::privacy_trusted_title());
    let trusted = prefs::get(&ctx).trusted_domains;
    if trusted.is_empty() {
        controls::empty(ui, texts::privacy_trusted_empty());
        return;
    }
    for domain in &trusted {
        if controls::action_row(ui, domain, "", None, Some(RowButton::new(common::remove()))) {
            prefs::update(&ctx, |p| p.trusted_domains.retain(|d| d != domain));
        }
    }
}

/// What a notification gives away, on every device of the account.
fn messages(ui: &mut Ui, app: &AppCtx, s: &mut Notices) {
    s.poll(app);
    let (stored, busy) = s.stored(app);
    controls::group_legend(ui, notifications::privacy_title());
    let mut hide = stored.hide_content;
    let named = Named::new(notifications::privacy_hide_content())
        .hint(notifications::privacy_hide_content_hint());
    if controls::switch_row(ui, "hide-content", named, &mut hide, busy) {
        let next = NotificationPrivacy {
            hide_content: hide,
            ..stored
        };
        s.save(app, Part::HideContent, next);
    }
    s.failed_note(ui, Part::HideContent);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click_node, click_role, id_of, launcher, wait_for, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

    const MESSAGES: &str = "Nachrichtenanfragen von Servermitgliedern";
    const FRIENDS: &str = "Freundschaftsanfragen von";
    const CARD: &str = "Ganzes Profil nur Freunden";

    fn switch(h: &Harness<'_>, label: &str) -> Option<Toggled> {
        h.query_all_by_role_and_label(Role::Switch, label)
            .next()?
            .accesskit_node()
            .toggled()
    }

    fn messages(h: &Harness<'_>) -> Option<Toggled> {
        switch(h, MESSAGES)
    }

    /// The choice the select for friend requests shows, once it is drawn.
    fn friends(h: &Harness<'_>) -> Option<String> {
        h.query_all_by_role_and_label(Role::ComboBox, FRIENDS)
            .next()?
            .accesskit_node()
            .value()
    }

    /// The server's `/privacy`, kept in `kept`; each PUT is logged in
    /// `puts`, and answered with 500 while `failing` says so.
    fn privacy_api(kept: Arc<Mutex<Value>>, puts: Arc<Mutex<Vec<Value>>>) -> FakeApi {
        FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
            ("GET", "/privacy") => Some(Reply::json(kept.lock().clone())),
            ("PUT", "/privacy") => {
                let patch: Value = serde_json::from_str(body).ok()?;
                puts.lock().push(patch.clone());
                if patch.get("friend_requests").is_some() {
                    return Some(Reply::error(500, "internal"));
                }
                let mut stored = kept.lock();
                for (key, value) in patch.as_object()? {
                    stored[key] = value.clone();
                }
                Some(Reply::json(stored.clone()))
            }
            _ => workspace(method, path),
        })
    }

    /// GEL-320: the page shows the account's stored choices; a change
    /// saves only itself at once, and a failed one comes back with a note.
    #[test]
    fn the_request_settings_show_the_stored_values_and_save_a_change() {
        let _config = TempConfig::new("settings-privacy-requests");
        let kept = Arc::new(Mutex::new(
            json!({"message_requests": false, "friend_requests": "code", "card_friends_only": false}),
        ));
        let puts: Arc<Mutex<Vec<Value>>> = Arc::default();
        let api = privacy_api(kept, puts.clone());
        let mut harness = launcher(&api, "/settings/privacy");
        wait_for(&mut harness, "the stored settings", |h| {
            friends(h).is_some()
        });
        wait_until_idle(&mut harness);
        assert_eq!(messages(&harness), Some(Toggled::False));
        assert_eq!(
            friends(&harness).as_deref(),
            Some("Nur mit meinem Freundescode")
        );

        click_node(&mut harness, MESSAGES, |h| {
            h.query_all_by_role_and_label(Role::Switch, MESSAGES)
                .next()
                .map(id_of)
        });
        wait_for(&mut harness, "the save", |h| {
            messages(h) == Some(Toggled::True)
        });
        wait_until_idle(&mut harness);
        assert_eq!(*puts.lock(), [json!({"message_requests": true})]);
        assert_eq!(messages(&harness), Some(Toggled::True));

        // The server turns the next one down: the earlier choice comes back.
        click_role(&mut harness, Role::ComboBox, FRIENDS);
        click_role(&mut harness, Role::ListBoxOption, "Niemandem");
        wait_for(&mut harness, "the note", |h| {
            h.query_by_role_and_label(Role::Alert, "Nicht gespeichert. Versuche es noch einmal.")
                .is_some()
        });
        wait_until_idle(&mut harness);
        assert_eq!(puts.lock()[1..], [json!({"friend_requests": "none"})]);
        assert_eq!(
            friends(&harness).as_deref(),
            Some("Nur mit meinem Freundescode")
        );
        assert_eq!(messages(&harness), Some(Toggled::True));
    }

    #[test]
    fn the_profile_card_shows_to_friends_alone_once_switched() {
        let _config = TempConfig::new("settings-privacy-card");
        let stored = json!({"message_requests": true, "friend_requests": "everyone", "card_friends_only": false});
        let puts: Arc<Mutex<Vec<Value>>> = Arc::default();
        let api = privacy_api(Arc::new(Mutex::new(stored)), puts.clone());
        let mut harness = launcher(&api, "/settings/privacy");
        wait_for(&mut harness, "the stored settings", |h| {
            switch(h, CARD) == Some(Toggled::False)
        });
        wait_until_idle(&mut harness);
        click_node(&mut harness, CARD, |h| {
            h.query_all_by_role_and_label(Role::Switch, CARD)
                .next()
                .map(id_of)
        });
        wait_for(&mut harness, "the save", |h| {
            switch(h, CARD) == Some(Toggled::True) && !puts.lock().is_empty()
        });
        wait_until_idle(&mut harness);
        assert_eq!(*puts.lock(), [json!({"card_friends_only": true})]);
        assert_eq!(switch(&harness, CARD), Some(Toggled::True));
    }

    /// GEL-200: the section's address waits for the stored settings.
    #[test]
    fn the_requests_address_opens_on_its_heading() {
        use egui::accesskit::Role;
        let _config = TempConfig::new("settings-privacy-address");
        let kept = Arc::new(Mutex::new(
            json!({"message_requests": true, "friend_requests": "everyone", "card_friends_only": false}),
        ));
        let api = privacy_api(kept, Arc::default());
        let mut harness = launcher(&api, "/settings/privacy#requests");
        wait_for(&mut harness, "the section with the focus", |h| {
            h.query_by_role_and_label(Role::Heading, "Wer dich erreicht")
                .is_some_and(|heading| heading.accesskit_node().is_focused())
        });
    }

    /// GEL-320: a change on another device arrives as `pv` and is read
    /// again.
    #[test]
    fn a_change_elsewhere_is_read_again() {
        let _config = TempConfig::new("settings-privacy-requests-pv");
        let kept = Arc::new(Mutex::new(
            json!({"message_requests": true, "friend_requests": "everyone", "card_friends_only": false}),
        ));
        let api = privacy_api(kept.clone(), Arc::default());
        let mut harness = launcher(&api, "/settings/privacy");
        wait_for(&mut harness, "the stored settings", |h| {
            messages(h) == Some(Toggled::True)
        });
        wait_until_idle(&mut harness);

        *kept.lock() = json!({"message_requests": false, "friend_requests": "servers", "card_friends_only": false});
        api.gateway.push(json!({"op": "pv"}));
        wait_for(&mut harness, "the settings read again", |h| {
            messages(h) == Some(Toggled::False)
                && friends(h).as_deref() == Some("Mitgliedern gemeinsamer Server")
        });
    }
}
