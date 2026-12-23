//! The web client's routes (web/src/routes.tsx), so links, the parity
//! scenes and the "last place" memory use the same paths on both clients.

use gelabber_client::store::conversation_call;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Login,
    Register,
    ForgotPassword,
    ResetPassword,
    VerifyEmail,
    Invite(String),
    /// `/template/<code>` (GEL-142): what a template link holds.
    Template(String),
    /// `/`: the last place, or the first server.
    Home,
    Server(Uuid),
    Channel(Uuid, Uuid),
    ServerSettings(Uuid),
    /// `/s/<server>/whiteboard` (GEL-284).
    Whiteboard(Uuid),
    /// `/settings` and `/settings/$area`.
    Settings(Option<String>),
    Dms,
    /// `/d/friends` (#563): the friend list, requests and the friend code.
    Friends,
    /// `/friend/<code>` (GEL-285): the link to a friend code. Signed in,
    /// it opens [`Route::Friends`] with "Hinzufügen" open and the code in
    /// its field; nothing is sent before "Anfrage senden".
    Friend(String),
    /// `/d/requests` (#563): incoming message requests.
    DmRequests,
    /// `/d/operator` (GEL-191): the official messages from the operators,
    /// read-only.
    OperatorMessages,
    Dm(Uuid),
    Profile,
    NotFound(String),
    /// `/discover?q=&lang=`: the directory, its search and language filter.
    Discover(DiscoverSearch),
    /// `/join-requests` (GEL-150): the account's own requests to join a
    /// server, also while the directory is off.
    OwnRequests,
    /// `/sign-in/name#token=`: a first sign-in through a provider names
    /// its new account, signed in or not.
    SignInName,
    /// `/sign-in/code#ticket=`: the code of an account with two-factor
    /// sign-in, signed in or not.
    SignInCode,
    /// `/operator` and `/operator/$page`: the operator area, which the app
    /// hands to the system browser. Its old addresses, `/betrieb` and
    /// `/betrieb/$page` with [`OLD_OPERATOR_PAGES`], read as the new ones.
    Operator(Option<String>),
}

/// The directory's search in the address (`validateDiscoverSearch` in
/// web/src/discover/search.ts), so a reload keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscoverSearch {
    /// Trimmed, at most [`DiscoverSearch::QUERY_MAX`] characters, never
    /// empty.
    pub q: Option<String>,
    /// Two lowercase letters, a language code of the directory.
    pub lang: Option<String>,
    /// One of the topics this app knows (GEL-168).
    pub topic: Option<String>,
}

impl DiscoverSearch {
    /// `QUERY_MAX` of web/src/discover/rules.ts.
    pub const QUERY_MAX: usize = 100;

    /// What is left of `q`, `lang` and `topic` once checked like the web.
    pub fn new(q: Option<&str>, lang: Option<&str>, topic: Option<&str>) -> Self {
        let q = q
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| q.chars().take(Self::QUERY_MAX).collect());
        let lang = lang
            .filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase()))
            .map(str::to_owned);
        let topic = topic
            .filter(|key| gelabber_i18n::discovery::topic(key).is_some())
            .map(str::to_owned);
        Self { q, lang, topic }
    }

    /// From a query string such as `q=rust&lang=en&topic=music`,
    /// without the `?`.
    fn parse(query: &str) -> Self {
        let mut q = None;
        let mut lang = None;
        let mut topic = None;
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "q" if q.is_none() => q = Some(value.into_owned()),
                "lang" if lang.is_none() => lang = Some(value.into_owned()),
                "topic" if topic.is_none() => topic = Some(value.into_owned()),
                _ => {}
            }
        }
        Self::new(q.as_deref(), lang.as_deref(), topic.as_deref())
    }

    /// `?q=…&lang=…&topic=…`, or nothing when none is set.
    fn query(&self) -> String {
        let mut out = url::form_urlencoded::Serializer::new(String::new());
        if let Some(q) = &self.q {
            out.append_pair("q", q);
        }
        if let Some(lang) = &self.lang {
            out.append_pair("lang", lang);
        }
        if let Some(topic) = &self.topic {
            out.append_pair("topic", topic);
        }
        let query = out.finish();
        if query.is_empty() {
            query
        } else {
            format!("?{query}")
        }
    }
}

/// The operator area lived at `/betrieb/<page>` with German slugs until
/// GEL-257 (`OLD_OPERATOR_PAGES` in web/src/operator/areas.ts): old slug,
/// page. Operator mails already sent link there, so these forward for good.
pub const OLD_OPERATOR_PAGES: [(&str, &str); 6] = [
    ("einladungen", "invites"),
    ("konten", "accounts"),
    ("server", "servers"),
    ("meldungen", "reports"),
    ("feedback", "feedback"),
    ("auslastung", "usage"),
];

/// The message a channel's or a DM's address points at (`?m=`, GEL-310):
/// beside the route, not part of it, so the "last place" memory never
/// holds one.
pub fn message_in(href: &str) -> Option<Uuid> {
    let href = href.split('#').next().unwrap_or("");
    let (_, query) = href.split_once('?')?;
    Route::parse(href).conversation()?;
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == "m")
        .and_then(|(_, value)| Uuid::parse_str(&value).ok())
}

impl Route {
    /// The page of the call in `channel` on `server`: the voice channel's,
    /// or the conversation's whose call it is (GEL-322).
    pub fn of_call(server: Uuid, channel: Uuid) -> Self {
        if conversation_call(server, channel) {
            Self::Dm(channel)
        } else {
            Self::Channel(server, channel)
        }
    }

    /// A path, with its query: only `/discover` reads one.
    pub fn parse(path: &str) -> Self {
        let href = path.split('#').next().unwrap_or("");
        let (path, query) = href.split_once('?').unwrap_or((href, ""));
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let id = |s: &str| Uuid::parse_str(s).ok();
        match parts.as_slice() {
            [] => Self::Home,
            ["login"] => Self::Login,
            ["register"] => Self::Register,
            ["forgot-password"] => Self::ForgotPassword,
            ["reset-password"] => Self::ResetPassword,
            ["verify-email"] => Self::VerifyEmail,
            ["invite", code] => Self::Invite((*code).to_owned()),
            ["template", code] => Self::Template((*code).to_owned()),
            ["profile"] => Self::Profile,
            ["settings"] => Self::Settings(None),
            ["settings", area] => Self::Settings(Some((*area).to_owned())),
            ["d"] => Self::Dms,
            ["d", "friends"] => Self::Friends,
            ["friend", code] => Self::Friend((*code).to_owned()),
            ["d", "requests"] => Self::DmRequests,
            ["d", "operator"] => Self::OperatorMessages,
            ["d", c] => id(c).map_or_else(|| Self::NotFound(path.to_owned()), Self::Dm),
            ["s", s] => id(s).map_or_else(|| Self::NotFound(path.to_owned()), Self::Server),
            ["s", s, "settings"] => {
                id(s).map_or_else(|| Self::NotFound(path.to_owned()), Self::ServerSettings)
            }
            ["s", s, "whiteboard"] => {
                id(s).map_or_else(|| Self::NotFound(path.to_owned()), Self::Whiteboard)
            }
            ["s", s, "c", c] => match (id(s), id(c)) {
                (Some(s), Some(c)) => Self::Channel(s, c),
                _ => Self::NotFound(path.to_owned()),
            },
            ["discover"] => Self::Discover(DiscoverSearch::parse(query)),
            ["join-requests"] => Self::OwnRequests,
            ["sign-in", "name"] => Self::SignInName,
            ["sign-in", "code"] => Self::SignInCode,
            ["operator"] | ["betrieb"] => Self::Operator(None),
            ["operator", page] => Self::Operator(Some((*page).to_owned())),
            ["betrieb", page] => OLD_OPERATOR_PAGES
                .iter()
                .find(|(old, _)| old == page)
                .map_or_else(
                    || Self::NotFound(path.to_owned()),
                    |(_, new)| Self::Operator(Some((*new).to_owned())),
                ),
            _ => Self::NotFound(path.to_owned()),
        }
    }

    pub fn path(&self) -> String {
        match self {
            Self::Login => "/login".into(),
            Self::Register => "/register".into(),
            Self::ForgotPassword => "/forgot-password".into(),
            Self::ResetPassword => "/reset-password".into(),
            Self::VerifyEmail => "/verify-email".into(),
            Self::Invite(code) => format!("/invite/{code}"),
            Self::Template(code) => format!("/template/{code}"),
            Self::Home => "/".into(),
            Self::Server(s) => format!("/s/{s}"),
            Self::Channel(s, c) => format!("/s/{s}/c/{c}"),
            Self::ServerSettings(s) => format!("/s/{s}/settings"),
            Self::Whiteboard(s) => format!("/s/{s}/whiteboard"),
            Self::Settings(None) => "/settings".into(),
            Self::Settings(Some(area)) => format!("/settings/{area}"),
            Self::Dms => "/d".into(),
            Self::Friends => "/d/friends".into(),
            Self::Friend(code) => format!("/friend/{code}"),
            Self::DmRequests => "/d/requests".into(),
            Self::OperatorMessages => "/d/operator".into(),
            Self::Dm(c) => format!("/d/{c}"),
            Self::Profile => "/profile".into(),
            Self::NotFound(p) => p.clone(),
            Self::Discover(search) => format!("/discover{}", search.query()),
            Self::OwnRequests => "/join-requests".into(),
            Self::SignInName => "/sign-in/name".into(),
            Self::SignInCode => "/sign-in/code".into(),
            Self::Operator(None) => "/operator".into(),
            Self::Operator(Some(page)) => format!("/operator/{page}"),
        }
    }

    /// The conversation a message link opens in: a channel's or a DM's.
    pub fn conversation(&self) -> Option<Uuid> {
        match self {
            Self::Channel(_, c) | Self::Dm(c) => Some(*c),
            _ => None,
        }
    }

    /// The server the page belongs to.
    pub fn server(&self) -> Option<Uuid> {
        match self {
            Self::Server(s)
            | Self::Channel(s, _)
            | Self::ServerSettings(s)
            | Self::Whiteboard(s) => Some(*s),
            _ => None,
        }
    }

    /// Pages that are only for signed-out visitors (`requireAnonymous`).
    pub fn is_anonymous(&self) -> bool {
        matches!(
            self,
            Self::Login
                | Self::Register
                | Self::ForgotPassword
                | Self::ResetPassword
                | Self::VerifyEmail
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        let s = Uuid::from_u128(1);
        let c = Uuid::from_u128(2);
        for route in [
            Route::Login,
            Route::Home,
            Route::Server(s),
            Route::Channel(s, c),
            Route::ServerSettings(s),
            Route::Whiteboard(s),
            Route::Settings(None),
            Route::Settings(Some("appearance".into())),
            Route::Dms,
            Route::Friends,
            Route::DmRequests,
            Route::OperatorMessages,
            Route::Dm(c),
            Route::Invite("abc".into()),
            Route::Template("abc".into()),
            Route::Friend("K7QX-M2PD".into()),
        ] {
            assert_eq!(Route::parse(&route.path()), route);
        }
    }

    /// Leaving a server leaves its pages, and only its pages: from the
    /// rail, another server's page or the DMs stay open.
    #[test]
    fn a_servers_pages_name_it() {
        let (a, c) = (Uuid::from_u128(1), Uuid::from_u128(3));
        for route in [
            Route::Channel(a, c),
            Route::Server(a),
            Route::ServerSettings(a),
            Route::Whiteboard(a),
        ] {
            assert_eq!(route.server(), Some(a));
        }
        assert_eq!(Route::Dms.server(), None);
        assert_eq!(Route::Dm(c).server(), None);
    }

    fn discover(q: Option<&str>, lang: Option<&str>) -> Route {
        Route::Discover(DiscoverSearch {
            q: q.map(str::to_owned),
            lang: lang.map(str::to_owned),
            topic: None,
        })
    }

    /// `/discover` keeps its search like `validateDiscoverSearch`.
    #[test]
    fn discover_reads_its_search() {
        for (href, route) in [
            ("/discover", discover(None, None)),
            ("/discover/", discover(None, None)),
            ("/discover?q=rust", discover(Some("rust"), None)),
            ("/discover?lang=en", discover(None, Some("en"))),
            (
                "/discover?q=Modell+bau&lang=de",
                discover(Some("Modell bau"), Some("de")),
            ),
            (
                "/discover?q=%20%20film%20&lang=de",
                discover(Some("film"), Some("de")),
            ),
            ("/discover?q=2026", discover(Some("2026"), None)),
            ("/discover?q=caf%C3%A9#oben", discover(Some("café"), None)),
            // Blank search and a language that is not a code are dropped.
            ("/discover?q=%20&lang=", discover(None, None)),
            ("/discover?lang=EN", discover(None, None)),
            ("/discover?lang=deu", discover(None, None)),
            ("/discover?lang=d1", discover(None, None)),
            ("/discover?other=1", discover(None, None)),
        ] {
            assert_eq!(Route::parse(href), route, "{href}");
        }
        // A topic this app does not know shows all.
        for (query, topic) in [("music", Some("music")), ("sports", None), ("", None)] {
            let Route::Discover(search) = Route::parse(&format!("/discover?topic={query}")) else {
                panic!("not discover");
            };
            assert_eq!(search.topic.as_deref(), topic);
        }
        let long = "ä".repeat(150);
        let Route::Discover(search) = Route::parse(&format!("/discover?q={long}")) else {
            panic!("not discover");
        };
        assert_eq!(search.q.unwrap().chars().count(), DiscoverSearch::QUERY_MAX);
        assert_eq!(
            Route::parse("/discover/x"),
            Route::NotFound("/discover/x".into())
        );
        // Other routes ignore a query.
        assert_eq!(Route::parse("/d?q=1"), Route::Dms);
    }

    /// `?m=` names a message of a channel or DM; elsewhere, or when it is
    /// no id, there is none, and the route stays the conversation's.
    #[test]
    fn a_message_link_names_its_message_beside_the_route() {
        let s = Uuid::from_u128(1);
        let c = Uuid::from_u128(2);
        let m = Uuid::from_u128(3);
        let channel = format!("/s/{s}/c/{c}?m={m}");
        assert_eq!(message_in(&channel), Some(m));
        assert_eq!(Route::parse(&channel), Route::Channel(s, c));
        assert_eq!(message_in(&format!("/d/{c}?m={m}")), Some(m));
        assert_eq!(message_in(&format!("/d/{c}?x=1&m={m}#chat")), Some(m));
        for href in [
            format!("/s/{s}/c/{c}"),
            format!("/s/{s}/c/{c}?m=abc"),
            format!("/s/{s}/c/{c}#m={m}"),
            format!("/s/{s}?m={m}"),
            format!("/d/friends?m={m}"),
            format!("/invite/abc?m={m}"),
        ] {
            assert_eq!(message_in(&href), None, "{href}");
        }
    }

    /// The name step of a provider sign-in; its token is in the fragment.
    #[test]
    fn sign_in_name_parses_and_writes() {
        assert_eq!(Route::parse("/sign-in/name"), Route::SignInName);
        assert_eq!(Route::parse("/sign-in/name#token=abc"), Route::SignInName);
        assert_eq!(Route::SignInName.path(), "/sign-in/name");
        assert!(!Route::SignInName.is_anonymous());
        assert_eq!(
            Route::parse("/sign-in/code?redirect=/s#ticket=abc"),
            Route::SignInCode
        );
        assert_eq!(Route::SignInCode.path(), "/sign-in/code");
        assert_eq!(Route::parse("/sign-in"), Route::NotFound("/sign-in".into()));
    }

    #[test]
    fn discover_writes_its_search() {
        assert_eq!(discover(None, None).path(), "/discover");
        assert_eq!(discover(Some("rust"), None).path(), "/discover?q=rust");
        assert_eq!(discover(None, Some("en")).path(), "/discover?lang=en");
        assert_eq!(
            discover(Some("rust & co"), Some("de")).path(),
            "/discover?q=rust+%26+co&lang=de"
        );
        for route in [
            discover(None, None),
            discover(Some("Modellbau-Keller"), Some("de")),
            discover(Some("50% _off_ #1?"), None),
            discover(Some("Українська"), Some("uk")),
        ] {
            assert_eq!(Route::parse(&route.path()), route);
        }
    }

    /// GEL-285: `/friend/<code>` names one code; without one, or with more,
    /// it is no page.
    #[test]
    fn a_friend_link_names_its_code() {
        assert_eq!(
            Route::parse("/friend/K7QX-M2PD"),
            Route::Friend("K7QX-M2PD".into())
        );
        assert_eq!(
            Route::parse("/friend/K7QX-M2PD/"),
            Route::Friend("K7QX-M2PD".into())
        );
        assert_eq!(
            Route::Friend("K7QX-M2PD".into()).path(),
            "/friend/K7QX-M2PD"
        );
        for path in ["/friend", "/friend/a/b"] {
            assert_eq!(Route::parse(path), Route::NotFound(path.into()), "{path}");
        }
        assert!(!Route::Friend("x".into()).is_anonymous());
    }

    /// The operator area's paths.
    #[test]
    fn operator_paths_round_trip() {
        for route in [
            Route::Operator(None),
            Route::Operator(Some("servers".into())),
            Route::Operator(Some("reports".into())),
        ] {
            assert_eq!(Route::parse(&route.path()), route);
        }
        assert_eq!(Route::parse("/operator/"), Route::Operator(None));
        assert_eq!(
            Route::parse("/operator/accounts?q=lena"),
            Route::Operator(Some("accounts".into()))
        );
        assert_eq!(
            Route::parse("/operator/servers/x"),
            Route::NotFound("/operator/servers/x".into())
        );
        assert!(!Route::Operator(None).is_anonymous());
    }

    /// The area's addresses until GEL-257, which operator mails already
    /// sent carry, read as the new ones; an old slug that was never a page
    /// is not found.
    #[test]
    fn old_operator_paths_read_as_the_new_ones() {
        for (old, new) in [
            ("/betrieb", "/operator"),
            ("/betrieb/", "/operator"),
            ("/betrieb/einladungen", "/operator/invites"),
            ("/betrieb/konten?q=lena", "/operator/accounts"),
            ("/betrieb/server", "/operator/servers"),
            ("/betrieb/meldungen", "/operator/reports"),
            ("/betrieb/feedback?entry=1#x", "/operator/feedback"),
            ("/betrieb/auslastung", "/operator/usage"),
        ] {
            assert_eq!(Route::parse(old), Route::parse(new), "{old}");
        }
        for old in [
            "/betrieb/unbekannt",
            "/betrieb/invites",
            "/betrieb/server/x",
        ] {
            assert_eq!(Route::parse(old), Route::NotFound(old.into()), "{old}");
        }
    }
}
