//! Links with their own text (`[text](url)`, GEL-333): what the reader sees
//! of where they go. Port of web/src/messages/linkText.ts; both are held to
//! linkText.cases.json next to it.

use url::Url;

use super::markdown::{invisible, safe_href};

/// Longer addresses are cut beside a link; its tooltip has the whole one.
const SHOWN_MAX: usize = 80;
const EDGES: &[char] = &[
    '(', ')', '[', ']', '{', '}', '<', '>', '"', '\'', '.', ',', ';', ':', '!', '?',
];

/// Whether the link's text is not simply its address.
pub fn is_masked(href: &str, text: &str) -> bool {
    safe_href(text).as_deref() != Some(href)
}

/// The address to show next to a link whose text looks like another one,
/// without a name before an `@`, which is not where it leads. None where the
/// text claims no address or the right one.
pub fn real_address(href: &str, text: &str) -> Option<String> {
    if !is_masked(href, text) {
        return None;
    }
    let mut target = Url::parse(href).ok()?;
    let honest = text.split_whitespace().all(|word| {
        let seen: String = word.chars().filter(|c| !invisible(*c)).collect();
        let claim = seen.trim_matches(EDGES);
        let claim = match claim.get(..7) {
            Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &claim[7..],
            _ => claim,
        };
        leads_to(claim, &target)
    });
    if honest {
        return None;
    }
    // Refused only for addresses without a host, which hold neither.
    let _ = target.set_username("");
    let _ = target.set_password(None);
    let shown = target.as_str();
    Some(match shown.char_indices().nth(SHOWN_MAX) {
        Some((cut, _)) => format!("{}…", &shown[..cut]), // i18n-ok: an address, cut
        None => shown.to_owned(),
    })
}

/// `a.example`, `ada@a.example`, also with a port, a path or a query.
fn is_bare(claim: &str) -> bool {
    let authority = claim.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.split_once('@') {
        Some(("", _)) => return false,
        Some((_, host)) => host,
        None => authority,
    };
    let host = match host.split_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return false,
        None => host,
    };
    let Some((labels, last)) = host.rsplit_once('.') else {
        return false;
    };
    last.chars().count() >= 2
        && last.chars().all(char::is_alphabetic)
        && labels.split('.').all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
}

/// Whether `claim` is no address, or one that `target` is true to: the same
/// page, or only its site.
fn leads_to(claim: &str, target: &Url) -> bool {
    let full = claim.contains("://");
    if !full && !is_bare(claim) {
        return true;
    }
    let before_path = claim.split(['/', '?', '#']).next().unwrap_or_default();
    if !full && before_path.contains('@') {
        return target.scheme() == "mailto" && target.path().to_lowercase() == claim.to_lowercase();
    }
    let parsed = if full {
        Url::parse(claim)
    } else {
        Url::parse(&format!("https://{claim}"))
    };
    let Ok(url) = parsed else {
        return true;
    };
    let (site, page) = (site_of(&url), page_of(&url));
    page == page_of(target) || (page == site && site == site_of(target))
}

fn site_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    format!("{}{port}", host.strip_prefix("www.").unwrap_or(host))
}

fn page_of(url: &Url) -> String {
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    let hash = url.fragment().map(|f| format!("#{f}")).unwrap_or_default();
    let page = format!("{}{}{query}{hash}", site_of(url), url.path());
    page.strip_suffix('/').unwrap_or(&page).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        text: String,
        href: String,
        address: Option<String>,
    }

    #[test]
    fn shows_the_addresses_the_web_client_shows() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/linkText.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            assert_eq!(
                real_address(&case.href, &case.text),
                case.address,
                "„{}“ to {}",
                case.text,
                case.href
            );
        }
    }
}
