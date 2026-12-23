//! The window title. Signed out on a sign-in page it names the page and
//! the instance ("Anmelden – chat.example.org – Gelabber"), so a password
//! manager's auto-type can tell the sign-in from the chat and pick the
//! entry of that instance (GEL-80). Everywhere else it names the place,
//! as the browser tab does (GEL-315), behind the unread mark (`titleWith`,
//! [`tray::Unread::title`]).

use gelabber_client::State;

use super::tray;
use crate::route::Route;

/// The pages that take an address or a password.
fn form_title(route: &Route) -> Option<&'static str> {
    use gelabber_i18n::auth;
    Some(match route {
        Route::Login => auth::login_title(),
        Route::Register => auth::register_title(),
        Route::ForgotPassword => auth::forgot_title(),
        Route::ResetPassword => auth::reset_title(),
        _ => return None,
    })
}

/// The instance as the address names it: its host, with a port that is
/// not the scheme's own.
pub fn instance_host(base: &url::Url) -> Option<String> {
    let host = base.host_str()?;
    Some(match base.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// The place `route` shows, as the title names it: a channel as
/// `#Kanal · Server`, a post as `Forum › Titel · Server`, a DM as its
/// person, settings as "Einstellungen" (`usePlaceTitle` in
/// unreadIndicators.ts). Read from the state each time,
/// so a rename shows at once; `None` while the names are not loaded.
pub fn place(route: &Route, state: &State) -> Option<String> {
    match route {
        Route::Channel(server, channel) => {
            let detail = state.server_details.get(server)?;
            let listed = state.listed_channel(*channel);
            let found = detail.channels.iter().find(|c| c.id == listed)?;
            let name = match state.post_place(*channel) {
                Some(post) => gelabber_i18n::forums::place(found.name(), &post.title),
                None if found.kind.holds_posts() => found.name().to_owned(),
                None => format!("#{}", found.name()),
            };
            Some(format!("{name} · {}", detail.server.name))
        }
        Route::Dm(id) => state
            .dm(*id)
            .map(|d| d.peer.shown_name().to_owned())
            .or_else(|| state.group(*id).map(|g| state.group_label(g))),
        Route::OperatorMessages => state
            .operator_messages
            .as_ref()
            .map(|m| gelabber_i18n::dms::operator_title(&m.instance)),
        Route::Settings(_) => Some(gelabber_i18n::settings::title().to_owned()),
        Route::OwnRequests => Some(gelabber_i18n::discovery::own_title().to_owned()),
        _ => None,
    }
}

/// The title of the window on `route`, which shows `place`.
pub fn window_title(
    route: &Route,
    host: Option<&str>,
    place: Option<&str>,
    unread: tray::Unread,
) -> String {
    match (form_title(route), host) {
        (Some(page), Some(host)) => format!("{page} – {host} – Gelabber"),
        (Some(page), None) => format!("{page} – Gelabber"),
        (None, _) => unread.title(place),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_client::ChannelKind;
    use gelabber_i18n::Locale;

    fn host(url: &str) -> Option<String> {
        instance_host(&url::Url::parse(url).unwrap())
    }

    #[test]
    fn the_instance_is_its_host_with_a_port_of_its_own() {
        assert_eq!(
            host("https://chat.example.org/").as_deref(),
            Some("chat.example.org")
        );
        assert_eq!(
            host("https://chat.example.org:443/").as_deref(),
            Some("chat.example.org")
        );
        assert_eq!(
            host("http://127.0.0.1:5180/").as_deref(),
            Some("127.0.0.1:5180")
        );
    }

    #[test]
    fn sign_in_pages_name_the_page_and_the_instance() {
        let _locale = gelabber_i18n::on_this_thread(Locale::En);
        let host = Some("chat.example.org");
        let unread = tray::Unread {
            count: 3,
            any: true,
        };
        assert_eq!(
            window_title(&Route::Login, host, None, unread),
            "Sign in – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::Register, host, None, unread),
            "Create account – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::ForgotPassword, host, None, unread),
            "Forgot password – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::ResetPassword, host, None, unread),
            "New password – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::Login, None, None, unread),
            "Sign in – Gelabber"
        );
    }

    #[test]
    fn the_page_name_follows_the_language() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        assert_eq!(
            window_title(
                &Route::Login,
                Some("chat.example.org"),
                None,
                tray::Unread::default()
            ),
            "Anmelden – chat.example.org – Gelabber"
        );
    }

    #[test]
    fn other_pages_keep_the_unread_mark() {
        let host = Some("chat.example.org");
        let unread = tray::Unread {
            count: 3,
            any: true,
        };
        assert_eq!(
            window_title(&Route::Home, host, None, unread),
            "(3) Gelabber"
        );
        assert_eq!(
            window_title(
                &Route::Settings(None),
                host,
                Some("Einstellungen"),
                tray::Unread::default()
            ),
            "Einstellungen – Gelabber"
        );
    }

    /// GEL-315: the title names the channel and its server, the person of
    /// a DM or the settings, behind the unread mark; a sign-in page keeps
    /// its own (GEL-80).
    #[test]
    fn the_title_names_the_place() {
        use gelabber_client::{DirectMessage, ServerDetail};
        use serde_json::json;
        use uuid::Uuid;

        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let server = Uuid::from_u128(1);
        let channel = Uuid::from_u128(2);
        let dm = Uuid::from_u128(3);
        let at = "2026-01-01T00:00:00Z";
        let mut state = State::default();
        let detail: ServerDetail = serde_json::from_value(json!({
            "id": server, "name": "Lerngruppe", "owner_id": Uuid::from_u128(9),
            "icon_url": null, "created_at": at, "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "member_permissions": [], "blocked": false,
            "categories": [], "members": [], "roles": [],
            "channels": [{
                "id": channel, "server_id": server, "category_id": null,
                "name": "allgemein", "kind": "text", "created_at": at,
                "limited": false, "role_ids": [],
            }], "emoji": [],
        }))
        .unwrap();
        state.server_details.insert(server, detail);
        let conversation: DirectMessage = serde_json::from_value(json!({
            "id": dm, "kind": "dm", "callable": false, "created_at": at,
            "peer": { "id": Uuid::from_u128(4), "name": "Anna", "avatar_url": null },
        }))
        .unwrap();
        state.dms.push(conversation.into());

        let unread = tray::Unread {
            count: 3,
            any: true,
        };
        let title = |route: &Route, state: &State| {
            let place = place(route, state);
            window_title(route, Some("chat.example.org"), place.as_deref(), unread)
        };
        assert_eq!(
            title(&Route::Channel(server, channel), &state),
            "(3) #allgemein · Lerngruppe – Gelabber"
        );
        // A forum has no "#", and its post stands under it (GEL-272).
        let (forum, post) = (Uuid::from_u128(5), Uuid::from_u128(6));
        let detail = state.server_details.get_mut(&server).unwrap();
        let mut listed = detail.channels[0].clone();
        listed.id = forum;
        listed.kind = ChannelKind::Forum;
        listed.stored_name = "hilfe".into();
        detail.channels.push(listed);
        let row = serde_json::from_value(json!({
            "channel_id": post, "server_id": server, "forum_id": forum, "title": "Grüße",
            "following": true, "read_message_id": null, "read_at": null, "read_order": null,
            "membership_at": at, "latest_order": null, "unread_count": 0, "mention_count": 0,
            "suppress_everyone": false, "content_hidden": false,
        }))
        .unwrap();
        state.read.insert(post, row);
        assert_eq!(
            title(&Route::Channel(server, forum), &state),
            "(3) hilfe · Lerngruppe – Gelabber"
        );
        assert_eq!(
            title(&Route::Channel(server, post), &state),
            "(3) hilfe › Grüße · Lerngruppe – Gelabber"
        );
        assert_eq!(title(&Route::Dm(dm), &state), "(3) Anna – Gelabber");
        assert_eq!(
            title(&Route::Settings(None), &state),
            "(3) Einstellungen – Gelabber"
        );
        assert_eq!(title(&Route::Dms, &state), "(3) Gelabber");
        assert_eq!(
            title(&Route::Login, &state),
            "Anmelden – chat.example.org – Gelabber"
        );
        // A rename shows on the next look.
        let detail = state.server_details.get_mut(&server).unwrap();
        detail.server.name = "Abi 2027".into();
        detail.channels[0].stored_name = "hausaufgaben".into();
        assert_eq!(
            title(&Route::Channel(server, channel), &state),
            "(3) #hausaufgaben · Abi 2027 – Gelabber"
        );
        // Not loaded yet: the app's name alone.
        assert_eq!(
            title(&Route::Channel(server, Uuid::from_u128(7)), &state),
            "(3) Gelabber"
        );
    }
}
