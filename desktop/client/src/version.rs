//! Which side has to update (GEL-283). The server names its version in the
//! session answer (`server_version`) and in each gateway `ok` frame (`v`);
//! a desktop app and a server may be one minor version apart either way
//! (AGENTS.md, "Judgment"). A server from before v0.15 names
//! none: then nothing is said.

/// This app's version.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// More than one minor version apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionGap {
    /// "Diese App ist zu alt für diesen Server": the app has to update.
    AppTooOld,
    /// "Dieser Server ist zu alt für diese App": the server has to.
    ServerTooOld,
}

/// `major.minor` at the start of `version` (`0.15.2`, `v0.15.0-rc.1`).
fn minor_of(version: &str) -> Option<(u64, u64)> {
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

/// Whether `version` is `major.minor` or later; `false` when it cannot be
/// read.
pub fn at_least(version: &str, major: u64, minor: u64) -> bool {
    minor_of(version).is_some_and(|v| v >= (major, minor))
}

/// Whether the server that named `version` takes name styles, role
/// gradients and role icons (GEL-82), and a card's effect, frame and tint
/// (GEL-335): v0.29 on, or one that named none yet. Remove in v0.30.
pub fn name_styles(version: Option<&str>) -> bool {
    version.is_none_or(|v| at_least(v, 0, 29))
}

/// Whether the server that named `version` puts roles on invite links
/// (GEL-127): v0.30 on, or one that named none yet. An older one leaves them
/// out without an error. Remove in v0.31.
pub fn invite_roles(version: Option<&str>) -> bool {
    version.is_none_or(|v| at_least(v, 0, 30))
}

/// Whether the server that named `version` has roles that members pick for
/// themselves (GEL-163): v0.30 on, or one that named none yet. Remove in
/// v0.31.
pub fn self_assignable_roles(version: Option<&str>) -> bool {
    version.is_none_or(|v| at_least(v, 0, 30))
}

/// Whether the server that named `version` keeps the answered requests to
/// join, declines all at once and lets who answers them write to the
/// person (GEL-146): v0.30 on, or one that named none yet. Remove in v0.31.
pub fn join_request_history(version: Option<&str>) -> bool {
    version.is_none_or(|v| at_least(v, 0, 30))
}

/// Whether the server that named `version` lists the account's own requests
/// to join (GEL-150): v0.30 on, or one that named none yet. Remove in v0.31.
pub fn own_join_requests(version: Option<&str>) -> bool {
    version.is_none_or(|v| at_least(v, 0, 30))
}

/// Whether the server that named `version` has starter layouts and template
/// links (GEL-142): v0.30 on, or one that named none yet. An older one makes
/// an ordinary server without an error. Remove in v0.31.
pub fn server_templates(version: Option<&str>) -> bool {
    version.is_none_or(|v| at_least(v, 0, 30))
}

/// Whether `app` and `server` are more than one minor version apart, and
/// which is behind. `None` when either version cannot be read.
pub fn gap(app: &str, server: &str) -> Option<VersionGap> {
    let (app, server) = (minor_of(app)?, minor_of(server)?);
    let behind =
        |old: (u64, u64), new: (u64, u64)| old.0 < new.0 || (old.0 == new.0 && old.1 + 1 < new.1);
    if behind(app, server) {
        Some(VersionGap::AppTooOld)
    } else if behind(server, app) {
        Some(VersionGap::ServerTooOld)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_minor_version_apart_either_way_is_fine() {
        for (app, server) in [
            ("0.15.0", "0.15.3"),
            ("0.15.0", "0.14.1"),
            ("0.14.1", "0.15.0"),
            ("v0.15.0", "0.16.0-rc.1"),
        ] {
            assert_eq!(gap(app, server), None, "{app} {server}");
        }
    }

    #[test]
    fn name_styles_from_v029_on() {
        assert!(!name_styles(Some("0.28.3")));
        assert!(name_styles(Some("0.29.0")));
        assert!(name_styles(None));
    }

    #[test]
    fn invite_roles_from_v030_on() {
        assert!(!invite_roles(Some("0.29.4")));
        assert!(invite_roles(Some("0.30.0")));
        assert!(invite_roles(None));
    }

    #[test]
    fn self_assignable_roles_from_v030_on() {
        assert!(!self_assignable_roles(Some("0.29.4")));
        assert!(self_assignable_roles(Some("0.30.0")));
        assert!(self_assignable_roles(None));
    }

    #[test]
    fn join_request_history_from_v030_on() {
        assert!(!join_request_history(Some("0.29.2")));
        assert!(join_request_history(Some("0.30.0")));
        assert!(join_request_history(None));
    }

    #[test]
    fn own_join_requests_from_v030_on() {
        assert!(!own_join_requests(Some("0.29.2")));
        assert!(own_join_requests(Some("0.30.0")));
        assert!(own_join_requests(None));
    }

    #[test]
    fn server_templates_from_v030_on() {
        assert!(!server_templates(Some("0.29.4")));
        assert!(server_templates(Some("0.30.0")));
        assert!(server_templates(None));
    }

    #[test]
    fn further_apart_says_who_has_to_update() {
        assert_eq!(gap("0.13.2", "0.15.0"), Some(VersionGap::AppTooOld));
        assert_eq!(gap("0.17.0", "0.15.0"), Some(VersionGap::ServerTooOld));
        assert_eq!(gap("0.99.0", "1.0.0"), Some(VersionGap::AppTooOld));
        assert_eq!(gap("1.0.0", "0.99.0"), Some(VersionGap::ServerTooOld));
    }

    #[test]
    fn at_least_compares_major_and_minor() {
        assert!(at_least("0.17.0", 0, 17));
        assert!(at_least("v0.18.0-rc.1", 0, 17));
        assert!(at_least("1.0.0", 0, 17));
        assert!(!at_least("0.16.3", 0, 17));
        assert!(!at_least("custom", 0, 17));
    }

    #[test]
    fn an_unreadable_version_says_nothing() {
        assert_eq!(gap("0.15.0", "custom"), None);
        assert_eq!(gap("dev", "0.15.0"), None);
    }
}
