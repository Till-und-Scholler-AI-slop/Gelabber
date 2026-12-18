//! The mails around a change of the account's address (GEL-273), in the
//! recipient's [`Locale`]: the link to the new address, the notice to an
//! address that already has an account, and the notice to the old address
//! once the change is done. `base` is the public URL without a trailing
//! slash.

use super::Locale;
use crate::config::OperatorContact;

/// The link that moves the account to the address this mail reached.
pub fn confirm_change(locale: Locale, base: &str, instance: &str, token: &str) -> (String, String) {
    match locale {
        Locale::De => (
            "Bestätige deine neue E-Mail-Adresse für Gelabber".to_owned(),
            format!(
                "Hallo,\n\n\
                 diese Adresse wurde auf {instance} als neue E-Mail-Adresse eines \
                 Gelabber-Kontos angegeben. Öffne diesen Link, um sie zu \
                 bestätigen:\n\n\
                 {base}/confirm-email#token={token}\n\n\
                 Der Link gilt 24 Stunden und nur einmal. Erst dann ändert sich die \
                 Adresse des Kontos.\n\n\
                 Warst du das nicht? Dann ignoriere diese Mail; es ändert sich \
                 nichts.\n"
            ),
        ),
        Locale::En => (
            "Confirm your new email address for Gelabber".to_owned(),
            format!(
                "Hi,\n\n\
                 This address was entered on {instance} as the new email address of \
                 a Gelabber account. Open this link to confirm it:\n\n\
                 {base}/confirm-email#token={token}\n\n\
                 The link is valid for 24 hours and works once. Only then does the \
                 account's address change.\n\n\
                 Wasn't you? Then ignore this email; nothing changes.\n"
            ),
        ),
    }
}

/// Someone asked to move another account to this address, which already
/// has one. Worded like the notice of a registration with a known address.
pub fn in_use(locale: Locale, base: &str, instance: &str) -> (String, String) {
    match locale {
        Locale::De => (
            "Diese Adresse hat schon ein Gelabber-Konto".to_owned(),
            format!(
                "Hallo,\n\n\
                 gerade wollte jemand auf {instance} ein Gelabber-Konto auf diese \
                 Adresse umstellen. Mit dieser Adresse gibt es dort schon ein Konto, \
                 deshalb hat sich nichts geändert.\n\n\
                 Anmelden: {base}/login\n\
                 Passwort vergessen: {base}/forgot-password\n\n\
                 Warst du das nicht? Dann ignoriere diese Mail; an deinem Konto hat \
                 sich nichts geändert.\n"
            ),
        ),
        Locale::En => (
            "This address already has a Gelabber account".to_owned(),
            format!(
                "Hi,\n\n\
                 Someone just tried to move a Gelabber account on {instance} to this \
                 address. There already is an account with this address there, so \
                 nothing changed.\n\n\
                 Sign in: {base}/login\n\
                 Forgot password: {base}/forgot-password\n\n\
                 Wasn't you? Then ignore this email; nothing about your account has \
                 changed.\n"
            ),
        ),
    }
}

/// To the old address: the account now has `masked_new`, and password
/// resets go there. Whom to contact otherwise, and the settings where a
/// device that is still signed in can take the account back.
pub fn changed(
    locale: Locale,
    base: &str,
    instance: &str,
    masked_new: &str,
    contact: Option<&OperatorContact>,
) -> (String, String) {
    let contact = super::measure::contact(locale, contact, base);
    match locale {
        Locale::De => (
            "Deine E-Mail-Adresse bei Gelabber wurde geändert".to_owned(),
            format!(
                "Hallo,\n\n\
                 die E-Mail-Adresse deines Gelabber-Kontos auf {instance} wurde auf \
                 {masked_new} geändert. Mails zum Zurücksetzen des Passworts gehen \
                 jetzt dorthin, nicht mehr an diese Adresse.\n\n\
                 Warst du das nicht? Dann wende dich an den Betreiber: {contact}\n\
                 Bist du noch angemeldet, ändere unter Einstellungen → Sicherheit \
                 dein Passwort:\n\n\
                 {base}/settings/security\n"
            ),
        ),
        Locale::En => (
            "Your Gelabber email address was changed".to_owned(),
            format!(
                "Hi,\n\n\
                 The email address of your Gelabber account on {instance} was \
                 changed to {masked_new}. Password reset emails now go there, no \
                 longer to this address.\n\n\
                 Wasn't you? Then contact the operator: {contact}\n\
                 If you are still signed in, change your password under Settings → \
                 Security:\n\n\
                 {base}/settings/security\n"
            ),
        ),
    }
}
