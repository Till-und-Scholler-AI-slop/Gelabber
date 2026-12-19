//! What a page says about itself: OpenGraph, Twitter card and `<title>`,
//! read from the head with a small tag scanner, and author and date from
//! JSON-LD where OpenGraph has none. No DOM, no scripts run; the result is
//! plain text the client renders as text.

use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use url::Url;

pub const TITLE_MAX: usize = 256;
pub const DESCRIPTION_MAX: usize = 350;
pub const SITE_NAME_MAX: usize = 100;
pub const AUTHOR_MAX: usize = 100;
/// Images one card shows.
pub const IMAGES_MAX: usize = 4;
/// Names read for the author line; it is cut at [`AUTHOR_MAX`] anyway.
const AUTHORS_MAX: usize = 8;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Meta {
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    /// Who wrote the page, one or more names.
    pub author: Option<String>,
    /// The day the page gives, in the page's own time zone.
    pub published_on: Option<NaiveDate>,
    /// `#rrggbb`.
    pub theme_color: Option<String>,
    /// Absolute http(s) URLs of the preview images, at most [`IMAGES_MAX`],
    /// each once.
    pub images: Vec<Url>,
}

impl Meta {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.description.is_none() && self.images.is_empty()
    }
}

/// The page's text in the charset the header or a `<meta charset>`
/// declares (WHATWG labels, so `latin1` is windows-1252 as in browsers);
/// UTF-8 when none is declared or the label is unknown.
pub fn decode(body: &[u8], charset: Option<&str>) -> String {
    let declared = charset.map(str::to_owned).or_else(|| meta_charset(body));
    let encoding = declared
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    encoding.decode(body).0.into_owned()
}

fn meta_charset(body: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&body[..body.len().min(4096)]).to_ascii_lowercase();
    let at = head.find("charset=")? + "charset=".len();
    let value: String = head[at..]
        .trim_start_matches(['"', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (!value.is_empty()).then_some(value)
}

pub fn parse(html: &str, base: &Url) -> Meta {
    let mut og_title = None;
    let mut tw_title = None;
    let mut title_tag = None;
    let mut og_description = None;
    let mut tw_description = None;
    let mut description = None;
    let mut site_name = None;
    let mut og_images: Vec<String> = Vec::new();
    let mut tw_image = None;
    let mut authors: Vec<String> = Vec::new();
    let mut published = None;
    let mut theme_color = None;
    let mut scheme_color = None;

    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while let Some(off) = lower[i..].find('<') {
        let at = i + off;
        let rest = &lower[at..];
        if rest.starts_with("<!--") {
            i = lower[at..]
                .find("-->")
                .map_or(lower.len(), |end| at + end + 3);
            continue;
        }
        if rest.starts_with("</head") || rest.starts_with("<body") {
            break;
        }
        let name: String = rest[1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let Some(close) = tag_end(&lower, at) else {
            break;
        };
        match name.as_str() {
            "script" | "style" | "noscript" | "template" => {
                let end = format!("</{name}");
                i = lower[close..].find(&end).map_or(lower.len(), |e| close + e);
                continue;
            }
            "title" if title_tag.is_none() => {
                let end = lower[close..]
                    .find("</title")
                    .map_or(lower.len(), |e| close + e);
                title_tag = Some(html[close..end].to_owned());
                i = end;
                continue;
            }
            "meta" => {
                let attrs = attributes(&html[at + 5..close - 1]);
                let get = |key: &str| {
                    attrs
                        .iter()
                        .find(|(k, _)| k == key)
                        .map(|(_, v)| v.as_str())
                };
                let key = get("property")
                    .or_else(|| get("name"))
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if let Some(content) = get("content") {
                    match key.as_str() {
                        "og:image" => og_images.push(content.to_owned()),
                        // Other names of the image before them, or of the
                        // only one.
                        "og:image:url" | "og:image:secure_url" if og_images.is_empty() => {
                            og_images.push(content.to_owned());
                        }
                        "article:author" | "og:article:author" => authors.push(content.to_owned()),
                        _ => {}
                    }
                    let slot = match key.as_str() {
                        "og:title" => &mut og_title,
                        "twitter:title" => &mut tw_title,
                        "og:description" => &mut og_description,
                        "twitter:description" => &mut tw_description,
                        "description" => &mut description,
                        "og:site_name" => &mut site_name,
                        "twitter:image" | "twitter:image:src" => &mut tw_image,
                        "article:published_time" | "og:article:published_time" => &mut published,
                        // A page may give one per colour scheme; the one
                        // for every scheme goes first.
                        "theme-color" if get("media").is_some() => &mut scheme_color,
                        "theme-color" => &mut theme_color,
                        _ => &mut None,
                    };
                    if slot.is_none() {
                        *slot = Some(content.to_owned());
                    }
                }
            }
            _ => {}
        }
        i = close;
    }

    let mut images = image_urls(og_images, base);
    if images.is_empty() {
        images = image_urls(tw_image, base);
    }
    let mut author = author_line(authors);
    let mut published_on = published.as_deref().and_then(day);
    if author.is_none() || published_on.is_none() {
        for doc in json_ld(html, &lower) {
            for node in nodes(&doc) {
                author = author.or_else(|| author_line(names(&node["author"])));
                published_on = published_on.or_else(|| day(node["datePublished"].as_str()?));
            }
        }
    }
    Meta {
        title: clean(og_title.or(tw_title).or(title_tag), TITLE_MAX),
        description: clean(
            og_description.or(tw_description).or(description),
            DESCRIPTION_MAX,
        ),
        site_name: clean(site_name, SITE_NAME_MAX),
        author,
        published_on,
        theme_color: theme_color
            .as_deref()
            .and_then(color)
            .or_else(|| scheme_color.as_deref().and_then(color)),
        images,
    }
}

/// The first [`IMAGES_MAX`] http(s) addresses, each once: pages repeat an
/// image, also with only the scheme changed.
fn image_urls(raw: impl IntoIterator<Item = String>, base: &Url) -> Vec<Url> {
    let mut urls: Vec<Url> = Vec::new();
    for raw in raw {
        let Ok(url) = base.join(decode_entities(raw.trim()).as_str()) else {
            continue;
        };
        let same =
            |other: &Url| other[url::Position::BeforeHost..] == url[url::Position::BeforeHost..];
        if matches!(url.scheme(), "http" | "https") && !urls.iter().any(same) {
            urls.push(url);
            if urls.len() == IMAGES_MAX {
                break;
            }
        }
    }
    urls
}

/// The names as one line, each once. `article:author` is often a profile's
/// address, which is no name.
fn author_line(raw: Vec<String>) -> Option<String> {
    let mut line: Vec<String> = Vec::new();
    for name in raw.into_iter().take(AUTHORS_MAX) {
        if let Some(name) = clean(Some(name), AUTHOR_MAX)
            && !Url::parse(&name).is_ok_and(|url| url.has_host())
            && !line.contains(&name)
        {
            line.push(name);
        }
    }
    clean(Some(line.join(", ")), AUTHOR_MAX)
}

/// The day of an ISO 8601 date or date and time, as written.
fn day(raw: &str) -> Option<NaiveDate> {
    let raw = raw.trim();
    let date = NaiveDate::parse_from_str(raw.get(..10)?, "%Y-%m-%d").ok()?;
    // Year 1 is what some systems write for "no date".
    (matches!(raw.as_bytes().get(10), None | Some(b'T' | b't' | b' ')) && date.year() > 1)
        .then_some(date)
}

/// An opaque CSS colour as `#rrggbb`: the hex forms and `rgb()`. Names and
/// other functions are `None`.
fn color(raw: &str) -> Option<String> {
    let raw = raw.trim().to_ascii_lowercase();
    if let Some(digits) = raw.strip_prefix('#') {
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let digits = match digits.len() {
            3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
            _ => digits.to_owned(),
        };
        return match digits.len() {
            6 => Some(format!("#{digits}")),
            8 => digits.strip_suffix("ff").map(|rgb| format!("#{rgb}")),
            _ => None,
        };
    }
    let channels: Vec<u8> = raw
        .strip_prefix("rgb(")?
        .strip_suffix(')')?
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [r, g, b] = channels[..] else {
        return None;
    };
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// The page's JSON-LD blocks, also those in its body, where many sites put
/// them. One that is no JSON is left out.
fn json_ld(html: &str, lower: &str) -> Vec<Value> {
    let mut docs = Vec::new();
    let mut i = 0;
    while let Some(off) = lower[i..].find("<script") {
        let at = i + off;
        let Some(open) = tag_end(lower, at) else {
            break;
        };
        let end = lower[open..]
            .find("</script")
            .map_or(lower.len(), |e| open + e);
        let is_json_ld = attributes(&lower[at + "<script".len()..open - 1])
            .iter()
            .any(|(name, value)| name == "type" && value.trim() == "application/ld+json");
        if is_json_ld && let Ok(doc) = serde_json::from_str(&html[open..end]) {
            docs.push(doc);
        }
        i = end;
    }
    docs
}

/// What a JSON-LD block describes: itself, or its list or `@graph`.
fn nodes(doc: &Value) -> &[Value] {
    doc.as_array()
        .or_else(|| doc["@graph"].as_array())
        .map_or(std::slice::from_ref(doc), Vec::as_slice)
}

/// The names of an `author`: a name, a person or organisation, or a list.
fn names(author: &Value) -> Vec<String> {
    author
        .as_array()
        .map_or(std::slice::from_ref(author), Vec::as_slice)
        .iter()
        .filter_map(|one| one.as_str().or_else(|| one["name"].as_str()))
        .map(str::to_owned)
        .collect()
}

/// Index just past the `>` that ends the tag at `at`, quotes respected.
fn tag_end(lower: &str, at: usize) -> Option<usize> {
    let mut quote = None;
    for (n, c) in lower[at..].char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(at + n + 1),
            _ => {}
        }
    }
    None
}

/// `name="value"`, `name='value'` and `name=value`; names lowercased.
fn attributes(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = src.char_indices().peekable();
    loop {
        while chars
            .next_if(|(_, c)| c.is_whitespace() || *c == '/')
            .is_some()
        {}
        let Some(&(start, _)) = chars.peek() else {
            return out;
        };
        let mut end = start;
        while let Some((n, c)) =
            chars.next_if(|(_, c)| !c.is_whitespace() && *c != '=' && *c != '/')
        {
            end = n + c.len_utf8();
        }
        let name = src[start..end].to_ascii_lowercase();
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        if chars.next_if(|(_, c)| *c == '=').is_none() {
            if name.is_empty() {
                chars.next();
            }
            continue;
        }
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let value = match chars.peek() {
            Some(&(n, q @ ('"' | '\''))) => {
                chars.next();
                let from = n + 1;
                let mut to = src.len();
                for (m, c) in chars.by_ref() {
                    if c == q {
                        to = m;
                        break;
                    }
                }
                &src[from..to]
            }
            Some(&(n, _)) => {
                let mut to = n;
                while let Some((m, c)) = chars.next_if(|(_, c)| !c.is_whitespace()) {
                    to = m + c.len_utf8();
                }
                &src[n..to]
            }
            None => "",
        };
        if !name.is_empty() {
            out.push((name, value.to_owned()));
        }
    }
}

/// Entities decoded, whitespace collapsed, control characters dropped,
/// cut at `max` characters; empty is `None`.
pub fn clean(raw: Option<String>, max: usize) -> Option<String> {
    let text = decode_entities(&raw?);
    let mut out = String::new();
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = !out.is_empty();
        } else if !c.is_control() {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if out.chars().count() > max {
        out = out
            .chars()
            .take(max - 1)
            .collect::<String>()
            .trim_end()
            .to_owned();
        out.push('…');
    }
    (!out.is_empty()).then_some(out)
}

pub fn decode_entities(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // Bytes, not `str`: byte 12 may fall inside a character, and `;`
        // is ASCII, so its index is always a boundary.
        let Some(semi) = rest.as_bytes()[..rest.len().min(12)]
            .iter()
            .position(|b| *b == b';')
        else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let decoded = if let Some(num) = entity.strip_prefix('#') {
            let code = match num.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => num.parse().ok(),
            };
            code.and_then(char::from_u32)
                .filter(|c| *c != '\0')
                .map(String::from)
        } else {
            named(entity).map(String::from)
        };
        match decoded {
            Some(text) => {
                out.push_str(&text);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn named(entity: &str) -> Option<&'static str> {
    Some(match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "ndash" => "–",
        "mdash" => "—",
        "hellip" => "…",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "laquo" => "«",
        "raquo" => "»",
        "middot" => "·",
        "bull" => "•",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "euro" => "€",
        "auml" => "ä",
        "ouml" => "ö",
        "uuml" => "ü",
        "Auml" => "Ä",
        "Ouml" => "Ö",
        "Uuml" => "Ü",
        "szlig" => "ß",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://site.example/a/page").unwrap()
    }

    #[test]
    fn prefers_opengraph_then_twitter_then_title() {
        let html = r#"<!doctype html><html><head>
            <title>Plain &amp; simple</title>
            <meta name="twitter:title" content="Tw title">
            <meta property='og:title' content="OG &quot;title&quot;" />
            <meta name=description content=Fallback>
            <meta property="og:site_name" content="Site">
            <meta property="og:image" content="/img/card.png">
            <script>var x = "<meta property='og:description' content='no'>";</script>
            </head><body><meta property="og:description" content="too late"></body>"#;
        let meta = parse(html, &base());
        assert_eq!(meta.title.as_deref(), Some("OG \"title\""));
        assert_eq!(meta.description.as_deref(), Some("Fallback"));
        assert_eq!(meta.site_name.as_deref(), Some("Site"));
        assert_eq!(
            meta.images.iter().map(Url::as_str).collect::<Vec<_>>(),
            ["https://site.example/img/card.png"]
        );
        assert_eq!(meta.author, None);
        assert_eq!(meta.published_on, None);
        assert_eq!(meta.theme_color, None);
    }

    #[test]
    fn falls_back_to_the_title_tag() {
        let meta = parse("<head><TITLE>\n  Hello\n  World </TITLE></head>", &base());
        assert_eq!(meta.title.as_deref(), Some("Hello World"));
        assert!(meta.images.is_empty());
    }

    #[test]
    fn keeps_only_web_images_and_cuts_long_text() {
        let long = "x".repeat(1000);
        let html = format!(
            r#"<meta property="og:image" content="javascript:alert(1)"><meta property="og:description" content="{long}">"#
        );
        let meta = parse(&html, &base());
        assert!(meta.images.is_empty());
        let description = meta.description.unwrap();
        assert_eq!(description.chars().count(), DESCRIPTION_MAX);
        assert!(description.ends_with('…'));
    }

    #[test]
    fn reads_up_to_four_images_each_once() {
        let html = r#"
            <meta property="og:image" content="http://site.example/1.png">
            <meta property="og:image:secure_url" content="https://site.example/1.png">
            <meta property="og:image" content="https://site.example/1.png">
            <meta property="og:image" content="data:image/png;base64,AAAA">
            <meta property="og:image" content="/2.png">
            <meta property="og:image" content="/3.png?a=1&amp;b=2">
            <meta property="og:image" content="/4.png">
            <meta property="og:image" content="/5.png">
            <meta name="twitter:image" content="/tw.png">"#;
        let images = parse(html, &base()).images;
        assert_eq!(
            images.iter().map(Url::as_str).collect::<Vec<_>>(),
            [
                "http://site.example/1.png",
                "https://site.example/2.png",
                "https://site.example/3.png?a=1&b=2",
                "https://site.example/4.png",
            ]
        );
    }

    fn author_and_day(html: &str) -> (Option<String>, Option<String>) {
        let meta = parse(html, &base());
        (meta.author, meta.published_on.map(|d| d.to_string()))
    }

    #[test]
    fn reads_author_and_day_from_opengraph() {
        // Late in the evening in the page's own zone: still that day.
        assert_eq!(
            author_and_day(
                r#"<meta property="article:author" content="Ada &amp; Co">
                   <meta property="article:author" content="Ben">
                   <meta property="article:author" content="Ben">
                   <meta property="article:published_time" content="2026-03-01T23:30:00-05:00">
                   <script type="application/ld+json">{"author": "Nein", "datePublished": "2020-01-01"}</script>"#
            ),
            (Some("Ada & Co, Ben".into()), Some("2026-03-01".into()))
        );
        assert_eq!(
            author_and_day(r#"<meta property="og:article:published_time" content="2026-03-01">"#),
            (None, Some("2026-03-01".into()))
        );
        for no_day in [
            "0001-01-01T00:00:00Z",
            "1. März 2026",
            "2026-13-01",
            "2026-03-012",
            "",
        ] {
            let html = format!(r#"<meta property="article:published_time" content="{no_day}">"#);
            assert_eq!(author_and_day(&html), (None, None), "{no_day}");
        }
        let long = "n".repeat(300);
        let html = format!(r#"<meta property="article:author" content="{long}">"#);
        assert_eq!(parse(&html, &base()).author.unwrap().chars().count(), 100);
    }

    #[test]
    fn reads_author_and_day_from_json_ld() {
        let expected = (Some("Ada, Ben".to_owned()), Some("2026-03-01".to_owned()));
        for doc in [
            r#"{"@type": "NewsArticle", "author": ["Ada", {"name": "Ben"}], "datePublished": "2026-03-01T08:00:00+01:00"}"#,
            r#"[{"@type": "WebSite"}, {"author": {"@type": "Person", "name": "Ada, Ben"}, "datePublished": "2026-03-01"}]"#,
            r#"{"@graph": [{"author": {"name": "Ada, Ben"}}, {"datePublished": "2026-03-01 08:00"}]}"#,
        ] {
            // A profile's address is no name, and the block is in the body.
            let html = format!(
                r#"<head><meta property="article:author" content="https://social.example/ada"></head>
                   <body><script>let a = 1 < 2;</script><script type='application/ld+json'>{doc}</script></body>"#
            );
            assert_eq!(author_and_day(&html), expected, "{doc}");
        }
        for broken in [
            r#"{"author": "#,
            "7",
            "[]",
            r#"{"author": 7, "datePublished": []}"#,
        ] {
            let html = format!(r#"<script type="application/ld+json">{broken}</script>"#);
            assert_eq!(author_and_day(&html), (None, None), "{broken}");
        }
    }

    #[test]
    fn reads_the_theme_color_as_hex() {
        for (raw, hex) in [
            ("#FF8800", Some("#ff8800")),
            (" #f80 ", Some("#ff8800")),
            ("#ff8800ff", Some("#ff8800")),
            ("rgb(255, 136, 0)", Some("#ff8800")),
            ("rgb(255 136 0)", Some("#ff8800")),
            ("#ff880080", None),
            ("#ff88", None),
            ("#ff880", None),
            ("#ää", None),
            ("rgb(300, 0, 0)", None),
            ("red;background:url(x)", None),
            ("", None),
        ] {
            let html = format!(r#"<meta name="theme-color" content="{raw}">"#);
            assert_eq!(parse(&html, &base()).theme_color.as_deref(), hex, "{raw}");
        }
        let both = r##"<meta name="theme-color" media="(prefers-color-scheme: dark)" content="#111">
            <meta name="theme-color" content="#222">"##;
        assert_eq!(parse(both, &base()).theme_color.as_deref(), Some("#222222"));
        let schemes =
            r##"<meta name="theme-color" media="(prefers-color-scheme: light)" content="#333">"##;
        assert_eq!(
            parse(schemes, &base()).theme_color.as_deref(),
            Some("#333333")
        );
    }

    #[test]
    fn survives_broken_markup() {
        for html in [
            "<meta",
            "<meta content=\"x",
            "<!-- open",
            "<title>open",
            "<<<>>>",
            "<meta =x>",
            "<script type=application/ld+json>{",
            "<script type='application/ld+json",
        ] {
            let _ = parse(html, &base());
        }
    }

    #[test]
    fn decodes_entities_and_latin1() {
        assert_eq!(
            decode_entities("a &lt;b&gt; &#252; &#xFC; &bogus; & x"),
            "a <b> ü ü &bogus; & x"
        );
        assert_eq!(decode(b"caf\xe9", Some("iso-8859-1")), "café");
        assert!(decode(b"<meta charset=\"windows-1252\">caf\xe9", None).ends_with("café"));
        assert_eq!(decode("café".as_bytes(), None), "café");
        assert_eq!(
            decode(b"\x93Euro\x94 \x80", Some("windows-1252")),
            "\u{201c}Euro\u{201d} \u{20ac}"
        );
        assert_eq!(decode(b"\x82\xa0", Some("shift_jis")), "\u{3042}");
    }

    /// An `&` followed by multi-byte characters, where byte 12 falls
    /// inside one, must not panic.
    #[test]
    fn entities_next_to_multibyte_text() {
        assert_eq!(decode_entities("& Jérôme über"), "& Jérôme über");
        assert_eq!(decode_entities("&amp;日本語"), "&日本語");
        assert_eq!(decode_entities("&#252;日本語"), "ü日本語");
        assert_eq!(
            clean(Some("Tom & Jerry 🎉 &amp;日本語".into()), 100).as_deref(),
            Some("Tom & Jerry 🎉 &日本語")
        );
    }
}
