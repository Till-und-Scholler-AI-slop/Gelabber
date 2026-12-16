//! What the person an operator's measure affects reads under it (GEL-176):
//! the reason, the end, whom to contact to object and, where they got the
//! mail about it, how to ask for a review. The blocked server's notice,
//! the delisted note in Verzeichnis and the refused sign-in of a disabled
//! account show it alike.

use chrono::{DateTime, Utc};
use egui::{Color32, Sense, Ui, Vec2};
use gelabber_client::{Http, LegalPageKind, Measure, PublicPages};
use gelabber_i18n::{Locale, auth, chat};

use crate::app::AppCtx;
use crate::platform::open_link;
use crate::rules::format_day;
use crate::screens::auth::layout::paragraph_link;
use crate::screens::chat::time::format_clock;
use crate::text::{self, Block, Rich};
use crate::theme::{Theme, space};
use crate::widgets::field::layout_unit;

/// Where "Wende dich an den Betreiber:" points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// The link's text: the address of a `mailto:`, the URL, or
    /// "Impressum".
    pub label: String,
    pub url: String,
}

/// The instance's contact as the operator set it, `mailto:<address>` or
/// an `https://` URL; without one, or with anything else, the imprint at
/// `imprint`.
pub fn contact(measure: &Measure, imprint: String) -> Contact {
    let given = measure.contact.as_deref().map_or("", str::trim);
    if let Some(address) = given.strip_prefix("mailto:") {
        let address = address.split('?').next().unwrap_or_default();
        if !address.is_empty() {
            return Contact {
                label: address.to_owned(),
                url: given.to_owned(),
            };
        }
    } else if given.starts_with("https://") {
        return Contact {
            label: given.to_owned(),
            url: given.to_owned(),
        };
    }
    Contact {
        label: auth::legal_imprint().to_owned(),
        url: imprint,
    }
}

/// The instance's imprint in the interface's language: the published one
/// (`/public-pages.json`), else where the operator's mails point
/// (`/de/impressum`, `/en/imprint`).
pub fn imprint(pages: Option<&PublicPages>, http: &Http) -> String {
    let locale = gelabber_i18n::get();
    let published = pages
        .and_then(|p| {
            p.legal
                .iter()
                .find(|(kind, _)| *kind == LegalPageKind::Imprint)
        })
        .and_then(|(_, page)| page.path(locale));
    let path = published.unwrap_or(match locale {
        Locale::De => "/de/impressum",
        Locale::En => "/en/imprint",
    });
    http.url(path)
}

/// "31. Januar 2027 um 00:00": the end in local time.
fn format_until(at: DateTime<Utc>) -> String {
    chat::time_full(&format_day(at), &format_clock(at))
}

/// The lines under the measure's headline, in `color`: the reason and the
/// end where the measure has them, the contact, and with `review` how to
/// ask for a review.
pub fn show(ui: &mut Ui, app: &AppCtx, measure: &Measure, review: bool, color: Color32) {
    let reason = measure.reason.as_deref().map(str::trim);
    if let Some(reason) = reason.filter(|r| !r.is_empty()) {
        line(ui, &auth::measure_reason(reason), color);
    }
    if let Some(until) = measure.until {
        line(ui, &auth::measure_until(&format_until(until)), color);
    }
    let to = contact(
        measure,
        imprint(app.public_pages.as_ref(), app.client.http()),
    );
    contact_line(ui, &to, color);
    if review {
        line(ui, auth::measure_review(), color);
    }
}

/// One wrapped line, 8px below the one before, read out as a label.
fn line(ui: &mut Ui, sentence: &str, color: Color32) {
    ui.add_space(space::S2);
    let block = Block::wrapped(ui, sentence, text::BODY, color, ui.available_width());
    let response = paint(ui, &block);
    crate::widgets::announce(&response, egui::Role::Label, sentence);
}

/// "Wende dich an den Betreiber: {contact}", the contact a link that opens
/// in the browser or mail program.
fn contact_line(ui: &mut Ui, to: &Contact, color: Color32) {
    let theme = Theme::of(ui.ctx());
    ui.add_space(space::S2);
    let prefix = auth::measure_contact();
    let link_style = text::BODY.weight(500.0);
    let block = Rich::new(text::BODY)
        .push(&format!("{prefix} "), text::BODY, color)
        .push(&to.label, link_style, theme.c.accent_text)
        .wrap(ui.available_width())
        .layout(ui);
    let top_left = ui.cursor().min;
    let response = paint(ui, &block);
    crate::widgets::announce(
        &response,
        egui::Role::Label,
        &format!("{prefix} {}", to.label),
    );
    if paragraph_link(ui, &block, top_left, 1, link_style, &to.label) {
        open_link(ui.ctx(), &to.url);
    }
}

fn paint(ui: &mut Ui, block: &Block) -> egui::Response {
    let size = Vec2::new(ui.available_width(), layout_unit(block.height()));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    block.paint(ui.painter(), rect.min);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(contact: Option<&str>) -> Measure {
        Measure {
            contact: contact.map(str::to_owned),
            ..Measure::default()
        }
    }

    /// A `mailto:` shows its address, an `https://` URL itself; anything
    /// else, or none, points to the imprint.
    #[test]
    fn the_contact_or_the_imprint() {
        let _german = gelabber_i18n::on_this_thread(Locale::De);
        let imprint = || "https://gelabber.example/de/impressum".to_owned();
        let to = |label: &str, url: &str| Contact {
            label: label.into(),
            url: url.into(),
        };
        assert_eq!(
            contact(&with(Some("mailto:abuse@example.org")), imprint()),
            to("abuse@example.org", "mailto:abuse@example.org")
        );
        assert_eq!(
            contact(
                &with(Some("mailto:abuse@example.org?subject=Sperre")),
                imprint()
            ),
            to(
                "abuse@example.org",
                "mailto:abuse@example.org?subject=Sperre"
            )
        );
        assert_eq!(
            contact(&with(Some("https://example.org/abuse")), imprint()),
            to("https://example.org/abuse", "https://example.org/abuse")
        );
        for other in [None, Some(""), Some("mailto:"), Some("ftp://example.org")] {
            assert_eq!(
                contact(&with(other), imprint()),
                to("Impressum", "https://gelabber.example/de/impressum"),
                "{other:?}"
            );
        }
    }
}
