//! The picture rules of "Profil" (web auth/rules.ts): which avatar is an
//! upload, which link is valid. The page itself is card.rs, as the web's
//! pages/ProfileForm.tsx. "Sicherheit" moved to security.rs, as the web's
//! to SecurityArea.tsx.

/// `isUploadedAvatar`: an image the API stores itself. v0.28 clients use
/// this very check, so an animated upload's address keeps its shape
/// (GEL-330).
pub fn is_uploaded_avatar(url: &str) -> bool {
    uploaded(url.trim(), "/api/avatars/")
}

/// `isStoredAvatar`: an account's upload, or a member's picture in one
/// server (`/api/server-avatars/{server}/{user}/{file}`, GEL-94).
pub fn is_stored_avatar(url: &str) -> bool {
    is_uploaded_avatar(url) || in_server(url.trim(), "/api/server-avatars/")
}

/// `isUploadedBanner`: an account's, or a member's in one server.
pub(crate) fn is_uploaded_banner(url: &str) -> bool {
    uploaded(url, "/api/banners/") || in_server(url, "/api/server-banners/")
}

/// `animatedAvatarUrl` (GEL-330): the animation of an uploaded animated
/// avatar. The server names an animated upload's file with a version-8 UUID
/// (`backend/api/src/avatars.rs` `UploadedAvatar`); its address serves the
/// still, `…/animated` the animation. None for any other address.
pub fn animated_avatar_url(url: &str) -> Option<String> {
    let file = url.strip_prefix("/api/avatars/")?.rsplit_once('/')?.1;
    let animated = uuid::Uuid::parse_str(file).is_ok_and(|file| file.get_version_num() == 8);
    (animated && uploaded(url, "/api/avatars/")).then(|| format!("{url}/animated"))
}

fn uploaded(url: &str, prefix: &str) -> bool {
    ids_after::<2>(url, prefix)
}

fn in_server(url: &str, prefix: &str) -> bool {
    ids_after::<3>(url, prefix)
}

/// `url` is `prefix` and `N` UUIDs between slashes.
fn ids_after<const N: usize>(url: &str, prefix: &str) -> bool {
    url.strip_prefix(prefix).is_some_and(|rest| {
        rest.split('/').count() == N && rest.split('/').all(|id| uuid::Uuid::parse_str(id).is_ok())
    })
}

/// `validateAvatarUrl`.
pub(crate) fn validate_avatar_url(raw: &str) -> Option<&'static str> {
    let v = raw.trim();
    if v.is_empty() || is_uploaded_avatar(v) {
        return None;
    }
    if v.chars().count() > 2048 {
        return Some("too_long");
    }
    // `get`: byte 8 may fall inside a multibyte character.
    let ok = v
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        && v[8..]
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && !"/.?#".contains(c))
        && !v.chars().any(char::is_whitespace);
    (!ok).then_some("invalid")
}

/// `avatarFieldAfterRemoval`: the link field once an immediate removal
/// succeeded. The removed picture goes (an upload or the saved link); a
/// different link typed while the removal ran stays, as an unsaved change.
pub(crate) fn avatar_field_after_removal(current: &str, removed: &str) -> String {
    let value = current.trim();
    if is_uploaded_avatar(value) || value == removed.trim() {
        String::new()
    } else {
        current.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_rules() {
        assert!(is_uploaded_avatar(
            "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d"
        ));
        assert!(!is_uploaded_avatar("/api/avatars/x/y"));
        // GEL-94: a server's picture is stored here too, but the account's
        // form does not take it for its own upload.
        const ID: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        let there = format!("/api/server-avatars/{ID}/{ID}/{ID}");
        assert!(is_stored_avatar(&there) && !is_uploaded_avatar(&there));
        assert!(!is_stored_avatar(&format!("/api/server-avatars/{ID}/{ID}")));
        assert!(!is_stored_avatar("https://example.org/a.png"));
        assert!(is_uploaded_banner(&format!("/api/banners/{ID}/{ID}")));
        assert!(is_uploaded_banner(&format!(
            "/api/server-banners/{ID}/{ID}/{ID}"
        )));
        assert!(!is_uploaded_banner(&there));
        // GEL-330: the address of an animated upload passes, as it must
        // for v0.28 clients, which have this very check.
        let animated = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d";
        assert!(is_uploaded_avatar(animated));
        assert_eq!(validate_avatar_url(animated), None);
        assert_eq!(validate_avatar_url(""), None);
        assert_eq!(validate_avatar_url("https://a.example/x.png"), None);
        assert_eq!(validate_avatar_url("http://a.example"), Some("invalid"));
        assert_eq!(validate_avatar_url("https:///x"), Some("invalid"));
    }

    /// GEL-330: only an uploaded avatar whose file name is a version-8 UUID
    /// has an animation, next to its still picture.
    #[test]
    fn an_animated_upload_names_its_animation() {
        let still = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d";
        assert_eq!(
            animated_avatar_url(still),
            Some(format!("{still}/animated"))
        );
        for other in [
            "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d".to_owned(),
            format!("{still}?animated"),
            format!("{still}/animated"),
            format!(" {still}"),
            "/api/avatars/x/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d".to_owned(),
            "https://cdn.example/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d".to_owned(),
            "/api/banners/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d".to_owned(),
        ] {
            assert_eq!(animated_avatar_url(&other), None, "{other}");
        }
    }

    /// One rule for removing the picture (GEL-101): the field empties for
    /// an upload and a link alike; a different link typed meanwhile stays.
    #[test]
    fn removal_empties_the_field_for_upload_and_link() {
        let upload = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        let link = "https://cdn.example/a.png";
        assert_eq!(avatar_field_after_removal(upload, upload), "");
        assert_eq!(avatar_field_after_removal(link, link), "");
        assert_eq!(
            avatar_field_after_removal(" https://cdn.example/a.png ", link),
            ""
        );
        assert_eq!(avatar_field_after_removal(link, upload), link);
    }

    /// A multibyte character across byte 8 once panicked the slice.
    #[test]
    fn avatar_urls_with_umlauts_are_checked_not_sliced() {
        assert_eq!(validate_avatar_url("http://ärzte.example"), Some("invalid"));
        assert_eq!(validate_avatar_url("a😀😀"), Some("invalid"));
        assert_eq!(validate_avatar_url("Avatar ö"), Some("invalid"));
        assert_eq!(validate_avatar_url("https://ärzte.example/a.png"), None);
    }
}
