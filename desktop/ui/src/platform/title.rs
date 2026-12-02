//! The window title. Signed out on a sign-in page it names the page and
//! the instance ("Anmelden – chat.example.org – Gelabber"), so a password
//! manager's auto-type can tell the sign-in from the chat and pick the
//! entry of that instance (GEL-80). Everywhere else it carries the unread
//! mark (`titleWith`, [`tray::Unread::title`]).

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

/// The title of the window on `route`.
pub fn window_title(route: &Route, host: Option<&str>, unread: tray::Unread) -> String {
    match (form_title(route), host) {
        (Some(page), Some(host)) => format!("{page} – {host} – Gelabber"),
        (Some(page), None) => format!("{page} – Gelabber"),
        (None, _) => unread.title(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            window_title(&Route::Login, host, unread),
            "Sign in – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::Register, host, unread),
            "Create account – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::ForgotPassword, host, unread),
            "Forgot password – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::ResetPassword, host, unread),
            "New password – chat.example.org – Gelabber"
        );
        assert_eq!(
            window_title(&Route::Login, None, unread),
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
        assert_eq!(window_title(&Route::Home, host, unread), "(3) Gelabber");
        assert_eq!(
            window_title(&Route::Settings(None), host, tray::Unread::default()),
            "Gelabber"
        );
    }
}
