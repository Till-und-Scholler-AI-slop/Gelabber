//! Links to this instance (GEL-310): which addresses in a message the app
//! opens itself instead of the system browser; `gelabber://` links
//! (GEL-312), which the system hands to the app; and links to other sites
//! (GEL-161), which ask before they open.

use std::ops::Range;

use url::{Position, Url};

use crate::route::Route;

/// The scheme the packages register for the app (gelabber.desktop,
/// installer.nsi) and the web's invite page links with.
pub const SCHEME: &str = "gelabber";

/// The first path segments of the pages the app opens itself; `/api/…`,
/// uploads and `/operator` stay the browser's.
const IN_APP: [&str; 9] = [
    "s",
    "d",
    "invite",
    "template",
    "friend",
    "settings",
    "discover",
    "join-requests",
    "profile",
];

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

/// An http(s) address on another site than this instance: asked about
/// before the browser opens it, unless its domain is trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outside {
    /// The address as the URL parser writes it: what is shown and opened.
    href: String,
    /// Where its host is in `href`.
    host: Range<usize>,
    /// The trusted-domain key: the host without one leading `www.`.
    domain: String,
}

impl Outside {
    /// The link, or `None` for this instance's own addresses, other
    /// schemes (`mailto:`) and what does not parse.
    pub fn parse(base: &Url, href: &str) -> Option<Self> {
        let url = Url::parse(href).ok()?;
        if !matches!(url.scheme(), "http" | "https") || own(base, &url) {
            return None;
        }
        let host_str = url.host_str()?;
        let domain = match host_str.strip_prefix("www.") {
            Some(rest) if !rest.is_empty() => rest,
            _ => host_str,
        }
        .to_owned();
        let start = url[..Position::BeforeHost].len();
        let end = url[..Position::AfterHost].len();
        Some(Self {
            href: url.into(),
            host: start..end,
            domain,
        })
    }

    pub fn href(&self) -> &str {
        &self.href
    }

    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The address before its host, the host, and the rest.
    pub fn parts(&self) -> (&str, &str, &str) {
        (
            &self.href[..self.host.start],
            &self.href[self.host.clone()],
            &self.href[self.host.end..],
        )
    }

    /// Whether `trusted`, sorted, holds its domain.
    pub fn trusted(&self, trusted: &[String]) -> bool {
        trusted
            .binary_search_by(|d| d.as_str().cmp(&self.domain))
            .is_ok()
    }
}

/// Adds `domain` to the sorted list `trusted`, once.
pub fn trust(trusted: &mut Vec<String>, domain: &str) {
    if let Err(at) = trusted.binary_search_by(|d| d.as_str().cmp(domain)) {
        trusted.insert(at, domain.to_owned());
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

    /// The page an http(s) address names, such as an invite link someone
    /// pasted into the address field.
    pub fn of_web(href: &str) -> Option<Self> {
        let (scheme, rest) = href
            .trim()
            .split_once("://")
            .unwrap_or(("https", href.trim()));
        if !["https", "http"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
        {
            return None;
        }
        Self::parse(&format!("{SCHEME}://{rest}"))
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
            (
                "https://chat.example.org/join-requests".into(),
                "/join-requests".into(),
            ),
            ("https://chat.example.org/profile".into(), "/profile".into()),
            // GEL-285: a friend code's link.
            (
                "https://chat.example.org/friend/K7QX-M2PD".into(),
                "/friend/K7QX-M2PD".into(),
            ),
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

    /// The domain a link is trusted by: its host in lower case, punycode
    /// for other scripts, without one leading `www.`.
    #[test]
    fn a_link_to_another_site_names_its_domain() {
        for (href, domain) in [
            ("https://example.org/plan", "example.org"),
            ("https://www.example.org/plan", "example.org"),
            ("HTTP://WWW.Example.ORG", "example.org"),
            ("https://www.www.example.org/", "www.example.org"),
            ("https://docs.example.org/a?b#c", "docs.example.org"),
            ("https://bücher.example/", "xn--bcher-kva.example"),
            ("https://www./", "www."),
            ("http://127.0.0.1:8080/x", "127.0.0.1"),
            ("https://[::1]/x", "[::1]"),
        ] {
            let link = Outside::parse(&base(), href).unwrap_or_else(|| panic!("{href}"));
            assert_eq!(link.domain(), domain, "{href}");
        }
    }

    /// The address as shown, cut around its host as written (with `www.`
    /// and any port after it); a name before an `@` is not the host.
    #[test]
    fn a_link_to_another_site_shows_its_host_apart() {
        for (href, parts) in [
            (
                "https://WWW.Example.org/Plan?x=1",
                ("https://", "www.example.org", "/Plan?x=1"),
            ),
            (
                "https://example.org:8443/a",
                ("https://", "example.org", ":8443/a"),
            ),
            (
                "https://chat.example.org@evil.test/login",
                ("https://chat.example.org@", "evil.test", "/login"),
            ),
            ("http://example.org", ("http://", "example.org", "/")),
        ] {
            let link = Outside::parse(&base(), href).unwrap_or_else(|| panic!("{href}"));
            assert_eq!(link.parts(), parts, "{href}");
        }
    }

    /// This instance's addresses, its app pages or not, and other schemes
    /// never ask.
    #[test]
    fn only_http_links_to_other_sites_ask() {
        for href in [
            "https://chat.example.org/s/a/c/b",
            "https://chat.example.org/api/uploads/x.png",
            "https://CHAT.example.org:443/",
            "mailto:lena@example.org",
            "ftp://example.org/file",
            "gelabber://example.org/invite/x",
            "not a link",
        ] {
            assert_eq!(Outside::parse(&base(), href), None, "{href}");
        }
        for href in [
            "http://chat.example.org/",
            "https://chat.example.org:8443/",
            "https://chat.example.org.evil.test/",
        ] {
            assert!(Outside::parse(&base(), href).is_some(), "{href}");
        }
    }

    /// Trusting keeps the list sorted and each domain once; a domain covers
    /// itself with and without `www.`, not its subdomains.
    #[test]
    fn a_trusted_domain_is_listed_once_and_covers_www() {
        let mut list = Vec::new();
        for domain in ["example.org", "b.example", "example.org", "a.example"] {
            trust(&mut list, domain);
        }
        assert_eq!(list, ["a.example", "b.example", "example.org"]);
        let link = |href| Outside::parse(&base(), href).expect("link");
        assert!(link("https://example.org/x").trusted(&list));
        assert!(link("https://WWW.example.org/x").trusted(&list));
        assert!(!link("https://docs.example.org/x").trusted(&list));
        assert!(!link("https://example.org.evil.test/x").trusted(&list));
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
                "gelabber://chat.example.org/friend/K7QX-M2PD".to_owned(),
                "https://chat.example.org",
                "/friend/K7QX-M2PD".to_owned(),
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
            "gelabber://chat.example.org/friend",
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

    /// The address field takes a page's address as the browser shows it,
    /// with or without its scheme.
    #[test]
    fn a_web_address_names_a_page() {
        for href in [
            "https://chat.example.org/invite/x",
            " chat.example.org/invite/x ",
            "HTTP://chat.example.org/invite/x",
        ] {
            let link = SchemeLink::of_web(href).unwrap_or_else(|| panic!("{href:?}"));
            assert_eq!(link.path(), "/invite/x", "{href:?}");
            assert!(link.is_on("https://chat.example.org"), "{href:?}");
        }
        for href in [
            "ftp://chat.example.org/invite/x",
            "https://chat.example.org/nope",
        ] {
            assert!(SchemeLink::of_web(href).is_none(), "{href:?}");
        }
    }
}
