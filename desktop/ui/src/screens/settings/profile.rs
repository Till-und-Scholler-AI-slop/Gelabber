//! The picture rules of "Profil" (web auth/rules.ts): which avatar is an
//! upload, which link is valid. The page itself is card.rs, as the web's
//! pages/ProfileForm.tsx. "Sicherheit" moved to security.rs, as the web's
//! to SecurityArea.tsx.

/// `isUploadedAvatar`: an image the API stores itself.
pub fn is_uploaded_avatar(url: &str) -> bool {
    uploaded(url.trim(), "/api/avatars/")
}

pub(crate) fn uploaded(url: &str, prefix: &str) -> bool {
    url.strip_prefix(prefix).is_some_and(|rest| {
        let mut parts = rest.split('/');
        matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some(a), Some(b), None) if uuid::Uuid::parse_str(a).is_ok() && uuid::Uuid::parse_str(b).is_ok()
        )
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
        assert_eq!(validate_avatar_url(""), None);
        assert_eq!(validate_avatar_url("https://a.example/x.png"), None);
        assert_eq!(validate_avatar_url("http://a.example"), Some("invalid"));
        assert_eq!(validate_avatar_url("https:///x"), Some("invalid"));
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
