//! Links to this instance (GEL-310): which addresses in a message the app
//! opens itself instead of the system browser; and `gelabber://` links
//! (GEL-312), which the system hands to the app.

use url::Url;

use crate::route::Route;

/// The scheme the packages register for the app (gelabber.desktop,
/// installer.nsi) and the web's invite page links with.
pub const SCHEME: &str = "gelabber";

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
    page(&url)
}

/// The path of `url`, with its query and fragment, when the app opens that
/// page itself.
fn page(url: &Url) -> Option<String> {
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
    match Route::parse(&in_app(base, href)?) {
        Route::Invite(code) => Some(code),
        _ => None,
    }
}

/// A `gelabber://<host>/<path>` link: an instance, named by its host and
/// port, and a page of it the app knows. Someone else's text, so only a
/// page the app opens itself, never an action: an invite still asks for
/// the click on "Beitreten".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemeLink {
    /// `https://<host>/<path>`: the scheme only an instance on another
    /// host is reached with.
    url: Url,
    /// The page, with its query and fragment.
    path: String,
}

impl SchemeLink {
    /// The link, or `None` when it is no `gelabber://` link to a page the
    /// app knows.
    pub fn parse(href: &str) -> Option<Self> {
        let (scheme, rest) = href.trim().split_once("://")?;
        if !scheme.eq_ignore_ascii_case(SCHEME) {
            return None;
        }
        // Read as https: host names are then checked, lowercased and
        // IDNA-encoded like any instance's address.
        let url = Url::parse(&format!("https://{rest}")).ok()?;
        if !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        let path = page(&url)?;
        if matches!(Route::parse(&path), Route::NotFound(_)) {
            return None;
        }
        Some(Self { url, path })
    }

    /// The page to open: a path with its query and fragment.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The instance's origin when the app is not on it yet: https.
    pub fn origin(&self) -> String {
        self.url.origin().ascii_serialization()
    }

    /// The host, with a port that is not the default, for the question
    /// before switching.
    pub fn host(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        }
    }

    /// Whether `origin` is the link's instance: the same host and port,
    /// whichever scheme, so a local instance on http opens its own links
    /// (the web writes them from `location.host`).
    pub fn is_on(&self, origin: &str) -> bool {
        Url::parse(origin)
            .is_ok_and(|o| o.host_str() == self.url.host_str() && o.port() == self.url.port())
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

    const S: &str = "00000000-0000-4000-8000-0000000000a1";
    const C: &str = "00000000-0000-4000-8000-0000000000c1";
    const M: &str = "00000000-0000-4000-8000-0000000000e1";

    /// Invite, channel, message and the other pages the app opens itself.
    #[test]
    fn scheme_links_name_an_instance_and_a_page() {
        for (href, origin, path) in [
            (
                "gelabber://chat.example.org/invite/Ab3x".to_owned(),
                "https://chat.example.org",
                "/invite/Ab3x".to_owned(),
            ),
            (
                format!("gelabber://chat.example.org/s/{S}/c/{C}?m={M}"),
                "https://chat.example.org",
                format!("/s/{S}/c/{C}?m={M}"),
            ),
            (
                format!("GELABBER://Chat.Example.ORG:8443/d/{C}"),
                "https://chat.example.org:8443",
                format!("/d/{C}"),
            ),
            (
                "gelabber://chat.example.org/discover?q=film".to_owned(),
                "https://chat.example.org",
                "/discover?q=film".to_owned(),
            ),
            (
                "gelabber://bücher.example/settings/appearance".to_owned(),
                "https://xn--bcher-kva.example",
                "/settings/appearance".to_owned(),
            ),
        ] {
            let link = SchemeLink::parse(&href).unwrap_or_else(|| panic!("{href}"));
            assert_eq!(link.origin(), origin, "{href}");
            assert_eq!(link.path(), path, "{href}");
        }
    }

    /// Only pages the app knows; anything else is refused whole.
    #[test]
    fn other_scheme_links_are_refused() {
        for href in [
            "",
            "gelabber://",
            "gelabber://chat.example.org",
            "gelabber://chat.example.org/",
            "gelabber://chat.example.org/login",
            "gelabber://chat.example.org/operator",
            "gelabber://chat.example.org/api/uploads/x.png",
            "gelabber://chat.example.org/s/not-an-id",
            "gelabber://chat.example.org/s/a/c/b",
            "gelabber://chat.example.org/invite",
            "gelabber://chat.example.org/invite/a/b",
            "gelabber://lena:secret@chat.example.org/invite/x",
            "gelabber://chat example.org/invite/x",
            "gelabber:invite/x",
            "https://chat.example.org/invite/x",
            "gelabberx://chat.example.org/invite/x",
        ] {
            assert_eq!(SchemeLink::parse(href), None, "{href}");
        }
    }

    /// The same host and port is the same instance, also on http; another
    /// host, port or a longer name is not.
    #[test]
    fn a_scheme_link_knows_its_instance() {
        let link = SchemeLink::parse("gelabber://chat.example.org/invite/x").expect("link");
        assert!(link.is_on("https://chat.example.org"));
        assert!(link.is_on("http://chat.example.org"));
        assert!(!link.is_on("https://chat.example.org:8443"));
        assert!(!link.is_on("https://other.example.org"));
        assert!(!link.is_on("https://chat.example.org.evil.test"));
        assert_eq!(link.host(), "chat.example.org");
        let local = SchemeLink::parse("gelabber://localhost:5180/invite/x").expect("link");
        assert!(local.is_on("http://localhost:5180"));
        assert!(!local.is_on("http://localhost"));
        assert_eq!(local.host(), "localhost:5180");
    }
}
