//! Desktop apps this server no longer supports (GEL-419). The server
//! supports clients of its own minor version and the one before (AGENTS.md,
//! "Supported versions"); an older desktop app gets `426 update_required`
//! on every `/api` request and on the `/ws` upgrade, so it can say "please
//! update" once instead of failing action by action.
//!
//! The version comes from the `User-Agent` the app sends,
//! `Gelabber-Desktop/<version> (<os>)` (`auth/device.rs`). It is a hint,
//! not a security check: browsers, other tools and an app whose version
//! cannot be read are answered as before.

use axum::extract::Request;
use axum::http::HeaderMap;
use axum::http::header::{ACCEPT_LANGUAGE, USER_AGENT};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::auth::device::DESKTOP_PREFIX;
use crate::error::ApiError;
use crate::i18n::Locale;

/// A version's major and minor number; the patch release does not matter
/// to the supported window.
pub type Minor = (u64, u64);

/// This server's version ([`crate::SERVER_VERSION`]).
pub use crate::SERVER_VERSION;

/// `major.minor` at the start of `version`; whatever follows the minor
/// number (`.1`, `.1-rc.1`) is ignored. `None` when it does not start with
/// two numbers.
pub fn minor_of(version: &str) -> Option<Minor> {
    let mut parts = version.trim().trim_start_matches('v').splitn(3, '.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts
        .next()?
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some((major, minor))
}

/// The oldest desktop app `server` supports: the minor version before its
/// own. `None` for a `x.0` server: what came before 1.0 is restated with
/// 1.0, so until then nothing is refused.
pub fn oldest_supported(server: Minor) -> Option<Minor> {
    let (major, minor) = server;
    minor.checked_sub(1).map(|before| (major, before))
}

/// The version of the desktop app in `agent`, if it is one and the version
/// can be read.
pub fn desktop_version(agent: &str) -> Option<Minor> {
    let rest = agent.strip_prefix(DESKTOP_PREFIX)?;
    let version = rest.split(|c: char| c.is_whitespace() || c == '(').next()?;
    minor_of(version)
}

/// Whether `server` refuses the client behind `headers`.
pub fn outdated(headers: &HeaderMap, server: Minor) -> bool {
    let Some(oldest) = oldest_supported(server) else {
        return false;
    };
    headers
        .get(USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .and_then(desktop_version)
        .is_some_and(|app| app < oldest)
}

/// Whether the client behind `headers` shows the chats of voice channels
/// (GEL-211) and so takes their unread rows (`GET /api/messages/unread`)
/// and, on `/ws`, their messages and typing. A desktop app says so itself
/// (`asked`: `?voice=1` there, `vc` in `?caps=` here); a v0.15 app does
/// not and gets none: it would count them on the server's badge and
/// announce them with no place to read them. The version in the
/// `User-Agent` cannot tell: an app built from the development line names
/// the last release's until the release bumps it. Browsers run this
/// server's own web client, and other tools are answered in full.
/// For v0.15 apps, remove in v0.17: then every client gets them.
pub fn knows_voice_chat(headers: &HeaderMap, asked: bool) -> bool {
    let desktop = headers
        .get(USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|agent| agent.starts_with(DESKTOP_PREFIX));
    !desktop || asked
}

/// The layer in front of `/api` and `/ws`.
pub async fn refuse_outdated(request: Request, next: Next) -> Response {
    let server = minor_of(SERVER_VERSION).expect("the workspace version is semver");
    if outdated(request.headers(), server) {
        let locale = request
            .headers()
            .get(ACCEPT_LANGUAGE)
            .and_then(Locale::from_accept_language)
            .unwrap_or_default();
        return ApiError::UpdateRequired(locale).into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn agent(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn reads_major_and_minor() {
        assert_eq!(minor_of("0.15.0"), Some((0, 15)));
        assert_eq!(minor_of("v0.14.1"), Some((0, 14)));
        assert_eq!(minor_of("1.2.3-rc.1"), Some((1, 2)));
        assert_eq!(minor_of("0.15-dev"), Some((0, 15)));
        for raw in ["", "0", "x.1.2", "0.x.1", "dev"] {
            assert_eq!(minor_of(raw), None, "{raw:?}");
        }
        assert!(minor_of(SERVER_VERSION).is_some());
    }

    #[test]
    fn the_app_version_comes_from_the_desktop_user_agent() {
        assert_eq!(
            desktop_version("Gelabber-Desktop/0.13.2 (linux)"),
            Some((0, 13))
        );
        // Apps before v0.10 send no system.
        assert_eq!(desktop_version("Gelabber-Desktop/0.9.0"), Some((0, 9)));
        assert_eq!(desktop_version("Gelabber-Desktop/my-build (linux)"), None);
        assert_eq!(
            desktop_version("Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0"),
            None
        );
    }

    #[test]
    fn a_server_supports_apps_of_its_minor_version_and_the_one_before() {
        let server = (0, 15);
        assert!(outdated(
            &agent("Gelabber-Desktop/0.13.9 (windows)"),
            server
        ));
        assert!(outdated(&agent("Gelabber-Desktop/0.9.0"), server));
        for supported in [
            "Gelabber-Desktop/0.14.0 (linux)",
            "Gelabber-Desktop/0.15.0 (linux)",
            // Newer apps are the app's to judge (GEL-283).
            "Gelabber-Desktop/0.16.0 (linux)",
            "Gelabber-Desktop/1.0.0 (linux)",
        ] {
            assert!(!outdated(&agent(supported), server), "{supported}");
        }
    }

    #[test]
    fn browsers_tools_and_unreadable_versions_pass() {
        let server = (0, 15);
        assert!(!outdated(&HeaderMap::new(), server));
        for other in [
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/131.0 Safari/537.36",
            "curl/8.11.0",
            "Gelabber-Desktop/custom (linux)",
        ] {
            assert!(!outdated(&agent(other), server), "{other}");
        }
    }

    // For v0.15 apps, remove in v0.17 with `knows_voice_chat`.
    #[test]
    fn only_a_desktop_app_that_does_not_ask_is_spared_voice_chats() {
        let v015 = agent("Gelabber-Desktop/0.15.0 (linux)");
        assert!(!knows_voice_chat(&v015, false));
        assert!(knows_voice_chat(&v015, true));
        for other in [
            HeaderMap::new(),
            agent("Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0"),
            agent("curl/8.11.0"),
        ] {
            assert!(knows_voice_chat(&other, false));
        }
    }

    #[test]
    fn a_first_minor_version_refuses_nothing_yet() {
        assert_eq!(oldest_supported((1, 0)), None);
        assert!(!outdated(&agent("Gelabber-Desktop/0.1.0 (linux)"), (1, 0)));
        assert_eq!(oldest_supported((1, 3)), Some((1, 2)));
    }
}
