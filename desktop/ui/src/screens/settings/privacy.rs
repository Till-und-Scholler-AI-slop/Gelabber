//! "Datenschutz" (pages/PrivacyArea.tsx): who may send the account message
//! and friend requests (GEL-320) and who sees its whole profile card
//! (GEL-102), kept in the account, then the domains whose links open
//! without the question before another site, on this device (GEL-161).

use egui::Ui;
use gelabber_client::{FriendRequestsFrom, PrivacyPatch, SET_PRIVACY};
use gelabber_i18n::{common, settings as texts};

use super::controls::{self, RowButton, Scope};
use super::{op_pending, prefs, settled};
use crate::app::AppCtx;
use crate::text::{self, Block};
use crate::theme::Theme;

#[derive(Default)]
pub struct State {
    saving: bool,
    /// The last save failed: its note shows under the group.
    failed: bool,
}

pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    requests(ui, app, s);
    trusted(ui);
}

/// The account's settings, each saved at once.
fn requests(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if s.saving
        && let Some(result) = settled(app, SET_PRIVACY)
    {
        s.saving = false;
        s.failed = result.is_err();
    }
    // Unknown until read, and from a v0.27 server, which keeps neither:
    // then there is nothing to set (remove in v0.29).
    let Some(stored) = app.client.with_state(|st| st.privacy) else {
        return;
    };
    let busy = s.saving || op_pending(app, SET_PRIVACY);
    let save = |s: &mut State, patch: PrivacyPatch| {
        s.saving = true;
        s.failed = false;
        app.client.set_privacy(patch);
    };
    let c = Theme::of(ui.ctx()).c;
    controls::group_legend(ui, texts::privacy_requests_title(), Some(Scope::Account));
    let mut messages = stored.message_requests;
    if controls::switch_row(
        ui,
        "message-requests",
        texts::privacy_requests_messages(),
        Some(texts::privacy_requests_messages_hint()),
        &mut messages,
        busy,
    ) {
        save(
            s,
            PrivacyPatch {
                message_requests: Some(messages),
                ..PrivacyPatch::default()
            },
        );
    }

    // Stacked row: label, hint, the select.
    let row_top = ui.cursor().min;
    ui.add_space(12.0);
    let name = texts::privacy_requests_friends();
    controls::paint(ui, ui.cursor().min, name, text::UI, c.text);
    ui.add_space(text::UI.line_px() + 4.0);
    controls::hint(ui, texts::privacy_requests_friends_hint());
    ui.add_space(10.0);
    let options: Vec<(String, String)> = FriendRequestsFrom::ALL
        .iter()
        .map(|from| (key(*from).to_owned(), label(*from).to_owned()))
        .collect();
    let widest = options
        .iter()
        .map(|(_, shown)| Block::single(ui, shown, text::BODY, c.text).width())
        .fold(0.0, f32::max);
    let mut chosen = key(stored.friend_requests).to_owned();
    let changed = controls::column(ui, widest + 12.0 + 34.0, |ui| {
        controls::select_named(ui, "friend-requests", Some(name), &options, &mut chosen)
    });
    if let Some(from) = FriendRequestsFrom::ALL
        .into_iter()
        .find(|from| key(*from) == chosen)
        .filter(|from| changed && !busy && *from != stored.friend_requests)
    {
        save(
            s,
            PrivacyPatch {
                friend_requests: Some(from),
                ..PrivacyPatch::default()
            },
        );
    }
    ui.add_space(12.0);
    crate::widgets::rule_h(
        ui.painter(),
        c.border,
        row_top.x..=row_top.x + ui.available_width(),
        ui.cursor().min.y,
    );
    ui.add_space(1.0);
    if let Some(mut friends_only) = stored.card_friends_only
        && controls::switch_row(
            ui,
            "card-friends-only",
            texts::privacy_card_friends_only(),
            Some(texts::privacy_card_friends_only_hint()),
            &mut friends_only,
            busy,
        )
    {
        save(
            s,
            PrivacyPatch {
                card_friends_only: Some(friends_only),
                ..PrivacyPatch::default()
            },
        );
    }
    if s.failed {
        ui.add_space(6.0);
        let w = ui.available_width();
        controls::read_paragraph(
            ui,
            "gelabber-privacy-requests-failed",
            egui::Role::Alert,
            texts::privacy_requests_failed(),
            text::META,
            c.danger,
            w,
        );
    }
    ui.add_space(32.0);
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
    let c = Theme::of(&ctx).c;
    controls::group_legend(ui, texts::privacy_trusted_title(), Some(Scope::Device));
    controls::hint(ui, texts::privacy_trusted_hint());
    ui.add_space(12.0);
    let trusted = prefs::get(&ctx).trusted_domains;
    if trusted.is_empty() {
        let empty = texts::privacy_trusted_empty();
        let shown = text::label(ui, empty, text::BODY.line_height(1.6), c.muted);
        crate::widgets::announce(&shown, egui::Role::Label, empty);
        return;
    }
    for domain in &trusted {
        if controls::action_row(ui, domain, "", None, Some(RowButton::new(common::remove()))) {
            prefs::update(&ctx, |p| p.trusted_domains.retain(|d| d != domain));
        }
    }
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

    const MESSAGES: &str = "Nachrichtenanfragen von Mitgliedern gemeinsamer Server";
    const FRIENDS: &str = "Freundschaftsanfragen von";
    const CARD: &str = "Vollständige Profilkarte nur Freunden zeigen";

    /// The switch `label`, once it is drawn.
    fn switch(h: &Harness<'_>, label: &str) -> Option<Toggled> {
        h.query_all_by_role_and_label(Role::Switch, label)
            .next()?
            .accesskit_node()
            .toggled()
    }

    /// The switch for message requests.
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

    /// GEL-320: Datenschutz shows the account's stored choices; a change
    /// saves only itself at once, and a failed one comes back with a note.
    #[test]
    fn the_request_settings_show_the_stored_values_and_save_a_change() {
        let _config = TempConfig::new("settings-privacy-requests");
        let kept = Arc::new(Mutex::new(
            json!({"message_requests": false, "friend_requests": "code"}),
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
            h.query_by_role_and_label(
                Role::Alert,
                "Die Einstellung konnte nicht gespeichert werden. Versuche es erneut.",
            )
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

    /// GEL-320: the group shows only where the server keeps the settings;
    /// a v0.27 server answers 404 and the page has only the trusted
    /// domains (remove in v0.29).
    #[test]
    fn the_request_settings_show_only_where_the_server_has_them() {
        for kept in [true, false] {
            let _config = TempConfig::new("settings-privacy-requests-old");
            let api = FakeApi::start(true, move |method, path, _| match (method, path) {
                ("GET", "/privacy") if kept => Some(Reply::json(
                    json!({"message_requests": true, "friend_requests": "everyone"}),
                )),
                _ => workspace(method, path),
            });
            let mut harness = launcher(&api, "/settings/privacy");
            wait_for(&mut harness, "the settings read", |h| {
                api.saw("GET /privacy")
                    && h.query_by_label(
                        "Noch keine. Im Dialog vor einem Link kannst du einer Domain vertrauen.",
                    )
                    .is_some()
            });
            wait_until_idle(&mut harness);
            assert_eq!(messages(&harness).is_some(), kept, "{kept}");
            assert_eq!(friends(&harness).is_some(), kept, "{kept}");
        }
    }

    /// GEL-102: the switch for the profile card says what others still see
    /// and saves only itself; a v0.28 server does not have it, and the page
    /// leaves it out (remove in v0.30).
    #[test]
    fn the_profile_card_shows_to_friends_alone_once_switched() {
        let _config = TempConfig::new("settings-privacy-card");
        let mut stored = json!({"message_requests": true, "friend_requests": "everyone"});
        for has_it in [false, true] {
            if has_it {
                stored["card_friends_only"] = json!(false);
            }
            let puts: Arc<Mutex<Vec<Value>>> = Arc::default();
            let api = privacy_api(Arc::new(Mutex::new(stored.clone())), puts.clone());
            let mut harness = launcher(&api, "/settings/privacy");
            wait_for(&mut harness, "the stored settings", |h| {
                messages(h).is_some()
            });
            wait_until_idle(&mut harness);
            if !has_it {
                assert_eq!(switch(&harness, CARD), None);
                continue;
            }
            assert_eq!(switch(&harness, CARD), Some(Toggled::False));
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
    }

    /// GEL-320: a change on another device arrives as `pv` and is read
    /// again.
    #[test]
    fn a_change_elsewhere_is_read_again() {
        let _config = TempConfig::new("settings-privacy-requests-pv");
        let kept = Arc::new(Mutex::new(
            json!({"message_requests": true, "friend_requests": "everyone"}),
        ));
        let api = privacy_api(kept.clone(), Arc::default());
        let mut harness = launcher(&api, "/settings/privacy");
        wait_for(&mut harness, "the stored settings", |h| {
            messages(h) == Some(Toggled::True)
        });
        wait_until_idle(&mut harness);

        *kept.lock() = json!({"message_requests": false, "friend_requests": "servers"});
        api.gateway.push(json!({"op": "pv"}));
        wait_for(&mut harness, "the settings read again", |h| {
            messages(h) == Some(Toggled::False)
                && friends(h).as_deref() == Some("Mitgliedern gemeinsamer Server")
        });
    }
}
