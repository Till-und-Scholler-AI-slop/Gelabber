//! Links to this instance (GEL-310): which addresses in a message the app
//! opens itself instead of the system browser.

use url::Url;

/// The first path segments of the pages the app opens itself; `/api/…`,
/// uploads and `/operator` stay the browser's.
const IN_APP: [&str; 6] = ["s", "d", "invite", "settings", "discover", "profile"];

/// Same scheme, host and port as the instance the app is signed in to.
fn own(base: &Url, url: &Url) -> bool {
    url.scheme() == base.scheme()
        && url.host_str() == base.host_str()
        && url.port_or_known_default() == base.port_or_known_default()
}

/// The path of `href`, with its query and fragment, when it is a page of
/// this instance the app opens itself.
pub fn in_app(base: &Url, href: &str) -> Option<String> {
    let url = Url::parse(href).ok()?;
    if !own(base, &url) {
        return None;
    }
    let first = url.path_segments()?.next()?;
    if !IN_APP.contains(&first) {
        return None;
    }
    let mut path = url.path().to_owned();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    if let Some(fragment) = url.fragment() {
        path.push('#');
        path.push_str(fragment);
    }
    Some(path)
}

/// The code of an invite link of this instance.
pub fn invite_code(base: &Url, href: &str) -> Option<String> {
    match crate::route::Route::parse(&in_app(base, href)?) {
        crate::route::Route::Invite(code) => Some(code),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://chat.example.org").expect("url")
    }

    #[test]
    fn pages_of_this_instance_open_in_the_app() {
        let c = "00000000-0000-4000-8000-0000000000c1";
        for (href, path) in [
            (
                format!("https://chat.example.org/s/a/c/{c}?m=1"),
                format!("/s/a/c/{c}?m=1"),
            ),
            ("https://chat.example.org/d/x".into(), "/d/x".into()),
            (
                "https://chat.example.org:443/invite/abc".into(),
                "/invite/abc".into(),
            ),
            (
                "https://chat.example.org/settings/appearance".into(),
                "/settings/appearance".into(),
            ),
            (
                "https://chat.example.org/discover?q=film".into(),
                "/discover?q=film".into(),
            ),
            ("https://chat.example.org/profile".into(), "/profile".into()),
            (
                "https://CHAT.example.org/s/a/c/b#chat".into(),
                "/s/a/c/b#chat".into(),
            ),
        ] {
            assert_eq!(
                in_app(&base(), &href).as_deref(),
                Some(path.as_str()),
                "{href}"
            );
        }
    }

    #[test]
    fn other_addresses_stay_the_browsers() {
        for href in [
            // Another instance, scheme or port.
            "https://other.example.org/s/a/c/b",
            "http://chat.example.org/s/a/c/b",
            "https://chat.example.org:8443/s/a/c/b",
            "https://chat.example.org.evil.test/s/a/c/b",
            // Pages the app does not open itself.
            "https://chat.example.org/",
            "https://chat.example.org/api/uploads/x.png",
            "https://chat.example.org/operator",
            "https://chat.example.org/login",
            "https://chat.example.org/support",
            "mailto:lena@chat.example.org",
            "not a link",
        ] {
            assert_eq!(in_app(&base(), href), None, "{href}");
        }
    }

    #[test]
    fn an_invite_link_names_its_code() {
        assert_eq!(
            invite_code(&base(), "https://chat.example.org/invite/Ab3x").as_deref(),
            Some("Ab3x")
        );
        assert_eq!(
            invite_code(&base(), "https://chat.example.org/invite"),
            None
        );
        assert_eq!(
            invite_code(&base(), "https://chat.example.org/invite/a/b"),
            None
        );
        assert_eq!(
            invite_code(&base(), "https://other.example.org/invite/Ab3x"),
            None
        );
        assert_eq!(invite_code(&base(), "https://chat.example.org/s/a"), None);
    }
}
