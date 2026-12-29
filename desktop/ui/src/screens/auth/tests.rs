//! The signed-out forms against the stand-in API (app/testkit.rs): rate
//! limits (useFormErrors, useCooldown) and the caps-lock hint
//! (PasswordField).

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};

use crate::app::testkit::{
    FakeApi, Reply, launcher, wait_for, wait_for_label, wait_for_path, wait_for_text,
};
use crate::app::testkit::{click, click_role, click_role_now, wait_until_idle};
use crate::platform::paths::testing::TempConfig;

/// A 429 with `Retry-After: 30` for `path`.
fn limited(path: &'static str) -> FakeApi {
    FakeApi::start(false, move |method, at, _| {
        (method == "POST" && at == path)
            .then(|| Reply::error(429, "rate_limited").header("Retry-After", "30"))
    })
}

/// The text or password input labelled `label`.
pub(crate) fn input<'t>(
    harness: &'t egui_kittest::Harness<'_, crate::Launcher>,
    label: &'t str,
) -> egui_kittest::Node<'t> {
    harness
        .query_all_by_label(label)
        .find(|n| {
            matches!(
                n.accesskit_node().role(),
                Role::TextInput | Role::PasswordInput
            )
        })
        .unwrap_or_else(|| panic!("no input {label:?}"))
}

pub(crate) fn value(harness: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> String {
    let node = input(harness, label);
    node.accesskit_node().value().unwrap_or_default()
}

pub(crate) fn type_into(
    harness: &mut egui_kittest::Harness<'_, crate::Launcher>,
    label: &str,
    text: &str,
) {
    input(harness, label).focus();
    harness.step();
    input(harness, label).type_text(text);
    harness.step();
}

/// Steps until `text` is painted: a card's heading or a field's error.
pub(crate) fn wait_for_painted(
    harness: &mut egui_kittest::Harness<'_, crate::Launcher>,
    text: &str,
) {
    wait_for(harness, text, |h| painted(h, text));
}

/// The message, and the submit button waiting the seconds out.
fn assert_cooldown(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) {
    wait_for_text(harness, "Zu viele Versuche. Bitte 30 Sekunden warten.");
    let button = harness.get_by_label_contains("Erneut versuchen in");
    assert_eq!(button.accesskit_node().role(), Role::Button);
    assert!(button.accesskit_node().is_disabled());
    let label = button.accesskit_node().label().unwrap_or_default();
    assert!(
        label == "Erneut versuchen in 30 s" || label == "Erneut versuchen in 29 s",
        "{label}"
    );
}

#[test]
fn login_waits_out_a_rate_limit() {
    let _config = TempConfig::new("auth-login-limit");
    let api = limited("/auth/login");
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Anmelden");
    assert_cooldown(&mut harness);
    // Enter does not send while it waits.
    let sent = api.seen.lock().len();
    harness.key_press(egui::Key::Enter);
    harness.run_steps(5);
    assert!(
        !api.seen.lock()[sent..]
            .iter()
            .any(|r| r == "POST /auth/login")
    );
}

#[test]
fn register_waits_out_a_rate_limit() {
    let _config = TempConfig::new("auth-register-limit");
    let api = limited("/auth/register");
    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, "Name");
    type_into(&mut harness, "Name", "Lena");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Registrieren");
    assert_cooldown(&mut harness);
}

/// A name ending in "(Operator)" is the operators' (GEL-191): the
/// server's `{"name": "reserved"}` says so under the field.
#[test]
fn register_says_an_operator_name_is_reserved() {
    let _config = TempConfig::new("auth-register-reserved");
    let api = FakeApi::start(false, |method, at, _| {
        (method == "POST" && at == "/auth/register").then(|| {
            Reply::status(
                422,
                serde_json::json!({"error": "validation_failed", "message": "validation_failed",
                                   "fields": {"name": "reserved"}}),
            )
        })
    });
    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, "Name");
    type_into(&mut harness, "Name", "gelabber.example.org (Operator)");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Registrieren");
    // The field's description says why.
    wait_for(&mut harness, "the reserved name", |h| {
        input(h, "Name").accesskit_node().description().as_deref()
            == Some("Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten.")
    });
}

#[test]
fn forgot_password_waits_out_a_rate_limit() {
    let _config = TempConfig::new("auth-forgot-limit");
    let api = limited("/auth/password-reset");
    let mut harness = launcher(&api, "/forgot-password");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    click_role(&mut harness, Role::Button, "Link schicken");
    assert_cooldown(&mut harness);
}

const RESET_NEEDS_OPERATOR: &str = "Diese Instanz verschickt keine E-Mails. Bitte die Person, die sie betreibt, dein Passwort zurückzusetzen.";

/// The card without mail (GEL-219): the heading, who resets the password
/// and the way back, no form that can only fail.
fn assert_reset_needs_operator(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) {
    wait_for_text(harness, RESET_NEEDS_OPERATOR);
    assert!(harness.query_by_label("E-Mail-Adresse").is_none());
    assert!(harness.query_by_label("Link schicken").is_none());
    assert_eq!(
        harness
            .get_by_label("Zurück zur Anmeldung")
            .accesskit_node()
            .role(),
        Role::Link
    );
}

#[test]
fn forgot_password_without_mail_says_who_resets_it() {
    let _config = TempConfig::new("auth-forgot-no-mail");
    let api = FakeApi::start(false, |method, at, _| {
        (method == "GET" && at == "/auth/mail")
            .then(|| Reply::json(serde_json::json!({"enabled": false})))
    });
    let mut harness = launcher(&api, "/forgot-password");
    assert_reset_needs_operator(&mut harness);
}

/// The stand-in answers the request as a server without a mailer does:
/// 404 `not_found`.
#[test]
fn forgot_password_answered_404_says_who_resets_it() {
    let _config = TempConfig::new("auth-forgot-404");
    let api = FakeApi::start(false, |_, _, _| None);
    let mut harness = launcher(&api, "/forgot-password");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    click_role(&mut harness, Role::Button, "Link schicken");
    assert_reset_needs_operator(&mut harness);
}

/// Without a wait the generic text, and the button stays.
#[test]
fn a_rate_limit_without_a_wait_says_so_generically() {
    let _config = TempConfig::new("auth-login-generic");
    let api = FakeApi::start(false, |method, at, _| {
        (method == "POST" && at == "/auth/login").then(|| Reply::error(429, "rate_limited"))
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Anmelden");
    wait_for_text(
        &mut harness,
        "Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen.",
    );
    assert!(
        harness
            .query_by_label_contains("Erneut versuchen in")
            .is_none()
    );
}

/// PasswordField: the Caps Lock warning while the field has focus.
#[test]
fn caps_lock_shows_under_the_password() {
    let _config = TempConfig::new("auth-caps");
    let api = FakeApi::start(false, |_, _, _| None);
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Passwort");
    input(&harness, "Passwort").focus();
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_none());
    harness.key_press(egui::Key::CapsLock);
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_some());
    // Typing with it on keeps it; a lowercase letter says it went off.
    input(&harness, "Passwort").type_text("ABC");
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_some());
    input(&harness, "Passwort").type_text("d");
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_none());
    // Uppercase without Shift turns it on; leaving the field hides it.
    input(&harness, "Passwort").type_text("E");
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_some());
    input(&harness, "E-Mail-Adresse").focus();
    harness.step();
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_none());
    // Not on the e-mail field.
    harness.key_press(egui::Key::CapsLock);
    harness.step();
    assert!(harness.query_by_label("Feststelltaste ist an").is_none());
}

/// A password manager's auto-type, `{USERNAME}{TAB}{PASSWORD}{ENTER}`,
/// signs in (GEL-80): the email field has focus on arrival, Tab moves to the
/// password, Enter there sends. Tab from the password reaches "Passwort
/// anzeigen" and then the submit button, as on the web. Both fields carry
/// their role and name for AccessKit.
#[test]
fn auto_type_signs_in() {
    use crate::app::testkit::focused_label;
    let _config = TempConfig::new("auth-auto-type");
    let sent = std::sync::Arc::new(parking_lot::Mutex::new(None::<serde_json::Value>));
    let seen = sent.clone();
    let api = FakeApi::start(false, move |method, at, body| {
        (method == "POST" && at == "/auth/login").then(|| {
            *seen.lock() = serde_json::from_str(body).ok();
            Reply::error(401, "invalid_credentials")
        })
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    harness.run_steps(2);
    assert_eq!(
        input(&harness, "E-Mail-Adresse").accesskit_node().role(),
        Role::TextInput
    );
    assert_eq!(
        input(&harness, "Passwort").accesskit_node().role(),
        Role::PasswordInput
    );
    assert_eq!(focused_label(&harness).as_deref(), Some("E-Mail-Adresse"));

    harness.event(egui::Event::Text("lena@example.test".into()));
    harness.step();
    harness.key_press(egui::Key::Tab);
    harness.step();
    assert_eq!(focused_label(&harness).as_deref(), Some("Passwort"));
    harness.event(egui::Event::Text("parity-pass-123".into()));
    harness.step();
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the sign-in request", |_| {
        sent.lock().is_some()
    });
    let body = sent.lock().clone().unwrap();
    assert_eq!(body["email"], "lena@example.test");
    assert_eq!(body["password"], "parity-pass-123");
}

/// Tab order of the sign-in form: email, password, its toggle, submit.
#[test]
fn tab_runs_email_password_submit() {
    use crate::app::testkit::focused_label;
    let _config = TempConfig::new("auth-tab-order");
    let api = FakeApi::start(false, |_, _, _| None);
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    harness.run_steps(2);
    let mut order = vec![focused_label(&harness).unwrap_or_default()];
    for _ in 0..3 {
        harness.key_press(egui::Key::Tab);
        harness.step();
        order.push(focused_label(&harness).unwrap_or_default());
    }
    assert_eq!(
        order,
        [
            "E-Mail-Adresse",
            "Passwort",
            "Passwort anzeigen",
            "Anmelden"
        ]
    );
}

/// A password pasted from a password manager's clipboard lands in the
/// masked field.
#[test]
fn a_pasted_password_signs_in() {
    let _config = TempConfig::new("auth-paste");
    let sent = std::sync::Arc::new(parking_lot::Mutex::new(None::<serde_json::Value>));
    let seen = sent.clone();
    let api = FakeApi::start(false, move |method, at, body| {
        (method == "POST" && at == "/auth/login").then(|| {
            *seen.lock() = serde_json::from_str(body).ok();
            Reply::error(401, "invalid_credentials")
        })
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    input(&harness, "Passwort").focus();
    harness.step();
    harness.event(egui::Event::Paste("parity-pass-123".into()));
    harness.step();
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the sign-in request", |_| {
        sent.lock().is_some()
    });
    assert_eq!(sent.lock().clone().unwrap()["password"], "parity-pass-123");
}

/// A mailed link's 64 hex digits.
const LINK: &str = "#token=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn reset_password_waits_out_a_rate_limit() {
    let _config = TempConfig::new("auth-reset-limit");
    let api = limited("/auth/password-reset/confirm");
    let mut harness = launcher(&api, &format!("/reset-password{LINK}"));
    wait_for_label(&mut harness, "Neues Passwort");
    type_into(&mut harness, "Neues Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Passwort speichern");
    assert_cooldown(&mut harness);
}

#[test]
fn verify_email_waits_out_a_rate_limit() {
    let _config = TempConfig::new("auth-verify-limit");
    let api = limited("/auth/verify-email");
    let mut harness = launcher(&api, &format!("/verify-email{LINK}"));
    wait_for_label(&mut harness, "Passwort");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Bestätigen");
    assert_cooldown(&mut harness);
}

/// A failed `/auth/mail` at launch (server restarting, offline) is not
/// "no mail": it is asked again, and "Passwort vergessen?" comes.
#[test]
fn a_failed_mail_check_is_retried() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-mail-retry");
    let down = Arc::new(AtomicBool::new(true));
    let flag = down.clone();
    let api = FakeApi::start(false, move |method, at, _| {
        (method == "GET" && at == "/auth/mail" && flag.swap(false, Ordering::SeqCst))
            .then(|| Reply::error(503, "unavailable"))
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    wait_for_label(&mut harness, "Passwort vergessen?");
    assert!(!down.load(Ordering::SeqCst));
}

/// The same form in English: labels, the button and the form's errors
/// come from the catalogs.
#[test]
fn login_speaks_english() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let _config = TempConfig::new("auth-login-english");
    let api = limited("/auth/login");
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Email address");
    assert!(harness.query_all_by_label("Register").next().is_some());
    type_into(&mut harness, "Email address", "lena@example.test");
    type_into(&mut harness, "Password", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Sign in");
    wait_for_text(&mut harness, "Too many attempts. Please wait 30 seconds.");
    harness.get_by_label_contains("Try again in");
}

/// An instance that published all three legal pages (issue #522).
fn published(method: &str, at: &str, _: &str) -> Option<Reply> {
    (method == "GET" && at == "/public-pages.json").then(|| {
        Reply::json(serde_json::json!({
            "version": 1,
            "landing": true,
            "legal": {
                "imprint": {"de": "/de/impressum", "en": "/en/imprint"},
                "privacy": {"de": "/de/datenschutz", "en": "/en/privacy"},
                "terms": {"de": "/de/nutzungsbedingungen", "en": "/en/terms"}
            }
        }))
    })
}

/// The links under the card, by their names, in the order they show.
fn legal_links(harness: &egui_kittest::Harness<'_, crate::Launcher>) -> Vec<String> {
    let mut links: Vec<_> = harness
        .query_all_by_role(Role::Link)
        .filter_map(|n| {
            let label = n.accesskit_node().label()?;
            let rect = n.accesskit_node().bounding_box()?;
            Some((rect.y0, rect.x0, label))
        })
        .filter(|(_, _, label)| {
            [
                "Impressum",
                "Datenschutz",
                "Nutzungsbedingungen",
                "Imprint",
                "Privacy",
                "Terms",
            ]
            .contains(&label.as_str())
        })
        .collect();
    links.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    links.into_iter().map(|(_, _, label)| label).collect()
}

/// AuthLayout `LegalLinks`: the published pages under the card, named,
/// in the reference's order, in a navigation called "Rechtliches"; a
/// click opens the page in the browser.
#[test]
fn login_links_the_published_legal_pages() {
    let _config = TempConfig::new("auth-legal");
    let opened = crate::platform::open_testing::Recording::start();
    let api = FakeApi::start(false, published);
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Nutzungsbedingungen");
    assert_eq!(
        legal_links(&harness),
        ["Impressum", "Datenschutz", "Nutzungsbedingungen"]
    );
    let nav = harness.get_by_label("Rechtliches");
    assert_eq!(nav.accesskit_node().role(), Role::Navigation);
    // Under the card: below the sign-in button.
    let below = |label: &str| {
        harness
            .get_by_role_and_label(Role::Link, label)
            .accesskit_node()
            .bounding_box()
            .expect("placed")
            .y0
    };
    let submit = harness
        .get_by_role_and_label(Role::Button, "Anmelden")
        .accesskit_node()
        .bounding_box()
        .expect("placed")
        .y1;
    assert!(below("Impressum") > submit);
    click_role(&mut harness, Role::Link, "Datenschutz");
    harness.run_steps(2);
    assert_eq!(opened.opened(), [format!("{}/de/datenschutz", api.origin)]);
    // The app stays where it was.
    assert!(harness.query_by_label("Passwort").is_some());
}

/// In English the English names and pages.
#[test]
fn legal_links_follow_the_language() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let _config = TempConfig::new("auth-legal-english");
    let opened = crate::platform::open_testing::Recording::start();
    let api = FakeApi::start(false, published);
    // /register links the terms in its card too (GEL-251).
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Terms");
    assert_eq!(legal_links(&harness), ["Imprint", "Privacy", "Terms"]);
    assert!(harness.query_by_label("Legal").is_some());
    click_role(&mut harness, Role::Link, "Terms");
    harness.run_steps(2);
    assert_eq!(opened.opened(), [format!("{}/en/terms", api.origin)]);
}

/// A page published in one language only is linked there in both.
#[test]
fn a_page_in_one_language_is_linked_in_the_other() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let _config = TempConfig::new("auth-legal-one-language");
    let opened = crate::platform::open_testing::Recording::start();
    let api = FakeApi::start(false, |method, at, _| {
        (method == "GET" && at == "/public-pages.json").then(|| {
            Reply::json(serde_json::json!({
                "version": 1, "landing": false,
                "legal": {"privacy": {"de": "/de/datenschutz"}}
            }))
        })
    });
    let mut harness = launcher(&api, "/forgot-password");
    wait_for_label(&mut harness, "Privacy");
    assert_eq!(legal_links(&harness), ["Privacy"]);
    click_role(&mut harness, Role::Link, "Privacy");
    harness.run_steps(2);
    assert_eq!(opened.opened(), [format!("{}/de/datenschutz", api.origin)]);
}

/// No file (404): no row, as on a self-hosted instance by default.
#[test]
fn no_published_pages_show_no_row() {
    let _config = TempConfig::new("auth-legal-none");
    let api = FakeApi::start(false, |_, _, _| None);
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    crate::app::testkit::wait_for(&mut harness, "the public pages", |_| {
        api.saw("GET /public-pages.json")
    });
    harness.run_steps(10);
    assert!(legal_links(&harness).is_empty());
    assert!(harness.query_by_label("Rechtliches").is_none());
}

/// The setup screen has no instance yet: never a row, even for an address
/// whose instance publishes pages.
#[test]
fn the_setup_screen_shows_no_legal_links() {
    let _config = TempConfig::new("auth-legal-setup");
    let api = FakeApi::start(false, published);
    let origin = api.origin.clone();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_max_steps(10_000)
        .build_eframe(move |cc| {
            crate::Launcher::setup(cc, Some(origin.clone()), None, Box::new(|_| {}))
        });
    harness.run();
    assert!(harness.query_by_label("Verbinden").is_some());
    assert!(legal_links(&harness).is_empty());
    assert!(harness.query_by_label("Rechtliches").is_none());
}

/// The column centres itself with the link row (the language switch at its
/// end) and the Google button counted in, as the web's `.auth-shell` with
/// both: as much room above the brand as below the switch, and it stays
/// put.
#[test]
fn the_column_is_centred_with_the_legal_links() {
    let _config = TempConfig::new("auth-legal-centred");
    let api = FakeApi::start(false, |method, at, body| {
        published(method, at, body).or_else(|| google(method, at))
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Nutzungsbedingungen");
    wait_for_label(&mut harness, "Über Google anmelden");
    harness.run_steps(4);
    let place = |harness: &egui_kittest::Harness<'_, crate::Launcher>| {
        let brand = harness
            .get_by_role_and_label(Role::Link, "Gelabber")
            .accesskit_node()
            .bounding_box()
            .expect("placed");
        let last = harness
            .get_by_role_and_label(Role::Button, "English")
            .accesskit_node()
            .bounding_box()
            .expect("placed");
        (brand.y0, last.y1)
    };
    let (top, bottom) = place(&harness);
    assert!(
        (top - (800.0 - bottom)).abs() <= 1.0,
        "brand at {top}, the switch ends at {bottom}"
    );
    harness.run_steps(4);
    assert_eq!(place(&harness), (top, bottom));
}

/// Records the textures each frame's shapes draw with, the first frame
/// too (the harness runs it while it is built).
struct DrawnTextures(std::sync::Arc<parking_lot::Mutex<Vec<Vec<egui::TextureId>>>>);

impl egui::Plugin for DrawnTextures {
    fn debug_name(&self) -> &'static str {
        "drawn-textures"
    }

    fn output_hook(&mut self, _: &egui::Context, output: &mut egui::FullOutput) {
        fn collect(shape: &egui::Shape, into: &mut Vec<egui::TextureId>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, into)),
                shape => into.push(shape.texture_id()),
            }
        }
        let mut drawn = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut drawn);
        }
        self.0.lock().push(drawn);
    }
}

/// The first page the app shows (the setup screen on a first start) draws
/// at once without its artwork, which comes from the image worker and shows
/// a few frames later: decoding it in the frame took some 0.6 s of CPU in a
/// test build (GEL-498).
#[test]
fn the_first_page_draws_before_its_artwork_is_decoded() {
    let _config = TempConfig::new("auth-artwork-worker");
    let frames: std::sync::Arc<parking_lot::Mutex<Vec<Vec<egui::TextureId>>>> =
        std::sync::Arc::default();
    let recorder = frames.clone();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_max_steps(4)
        .build_eframe(move |cc| {
            cc.egui_ctx.add_plugin(DrawnTextures(recorder.clone()));
            crate::Launcher::setup(cc, None, None, Box::new(|_| {}))
        });
    crate::app::testkit::wait_until_idle(&mut harness);
    let artwork = harness
        .ctx
        .tex_manager()
        .read()
        .allocated()
        .find(|(_, meta)| meta.name == "community-banner")
        .map(|(id, _)| *id)
        .expect("the artwork was decoded");
    let frames = frames.lock();
    assert!(
        !frames[0].contains(&artwork),
        "the first frame drew the artwork: it was decoded on the UI thread"
    );
    assert!(
        frames.last().expect("frames").contains(&artwork),
        "the artwork shows once it arrived"
    );
}

// ------------------------------------------------- sign-in with Google

/// `GET /auth/providers` listing Google.
fn google(method: &str, at: &str) -> Option<Reply> {
    (method == "GET" && at == "/auth/providers").then(|| {
        Reply::json(serde_json::json!({"providers": [{"id": "google", "name": "Google"}], "passkeys": false}))
    })
}

/// A failed `/auth/providers` (server restarting, offline) is not "no
/// providers": it is asked again, and the buttons come.
#[test]
fn a_failed_question_for_the_providers_is_asked_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-providers-retry");
    let down = AtomicBool::new(true);
    let api = FakeApi::start(false, move |method, at, _| {
        if (method, at) == ("GET", "/auth/providers") && down.swap(false, Ordering::SeqCst) {
            return Some(Reply::error(503, "unavailable"));
        }
        google(method, at)
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Über Google anmelden");
}

/// A stand-in for the system browser: it notes the provider's page and,
/// when `follow`, goes to it on a thread of its own (the app's loopback
/// receiver accepts only once `open` has returned).
fn browser(
    harness: &egui_kittest::Harness<'_, crate::Launcher>,
    follow: bool,
) -> std::sync::Arc<parking_lot::Mutex<Vec<String>>> {
    let opened: std::sync::Arc<parking_lot::Mutex<Vec<String>>> = std::sync::Arc::default();
    let seen = opened.clone();
    super::oidc::set_opener(
        &harness.ctx,
        std::sync::Arc::new(move |url: &str| {
            seen.lock().push(url.to_owned());
            if follow {
                let url = url.to_owned();
                std::thread::spawn(move || get(&url));
            }
            Ok(())
        }),
    );
    opened
}

/// A plain HTTP GET of `url` (`http://127.0.0.1:port/path?query`).
fn get(url: &str) {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("http://").expect("http");
    let (host, path) = rest.split_once('/').expect("path");
    let mut stream = std::net::TcpStream::connect(host).expect("connect");
    let request = format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).expect("write");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
}

/// `start`'s answer: the "provider" sends the browser straight back to the
/// app's loopback port with `code`, as the API's callback would.
fn back_to_the_app(body: &str, code: &str) -> Reply {
    let start: serde_json::Value = serde_json::from_str(body).expect("start body");
    let desktop = &start["desktop"];
    let url = format!(
        "http://127.0.0.1:{}/callback?state={}&code={code}",
        desktop["port"],
        desktop["state"].as_str().expect("state")
    );
    Reply::json(serde_json::json!({ "url": url }))
}

/// The provider button and the divider show only once the server lists a
/// provider, in both languages; it signs in on /login and signs up on
/// /register.
#[test]
fn the_google_button_shows_when_a_provider_is_listed() {
    let _config = TempConfig::new("auth-oidc-button");
    let none = FakeApi::start(false, |_, _, _| None);
    let mut harness = launcher(&none, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    harness.run_steps(10);
    assert!(harness.query_by_label("Über Google anmelden").is_none());
    assert!(harness.query_by_label("oder").is_none());

    let api = FakeApi::start(false, |method, at, _| google(method, at));
    let pages = [
        ("/login", "Über Google anmelden", "Über Google registrieren"),
        (
            "/register",
            "Über Google registrieren",
            "Über Google anmelden",
        ),
    ];
    for (route, label, other) in pages {
        let mut harness = launcher(&api, route);
        wait_for_label(&mut harness, label);
        let button = harness.get_by_label(label);
        assert_eq!(button.accesskit_node().role(), Role::Button);
        assert!(harness.query_by_label(other).is_none(), "{route}");
        assert!(api.saw("GET /auth/providers"));
    }
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Sign in with Google");
    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, "Sign up with Google");
}

/// A click opens the provider's page in the browser; the card waits with
/// "Weiter im Browser …" and "Abbrechen", which ends the wait.
#[test]
fn the_card_waits_for_the_browser_and_can_give_up() {
    let _config = TempConfig::new("auth-oidc-wait");
    let api = FakeApi::start(false, |method, at, _| {
        google(method, at).or_else(|| {
            (method == "POST" && at == "/auth/oidc/google/start").then(|| {
                Reply::json(serde_json::json!({"url": "https://accounts.example/o/auth?x=1"}))
            })
        })
    });
    let mut harness = launcher(&api, "/login?redirect=%2Finvite%2Fabc");
    let opened = browser(&harness, false);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    wait_for_label(&mut harness, "Weiter im Browser …");
    assert_eq!(
        opened.lock().as_slice(),
        ["https://accounts.example/o/auth?x=1"]
    );
    assert!(
        harness
            .get_by_label("Weiter im Browser …")
            .accesskit_node()
            .is_disabled()
    );
    // The card waits for the browser: the sign-in stays on its way.
    click_role_now(&mut harness, Role::Button, "Abbrechen");
    wait_for_label(&mut harness, "Über Google anmelden");
    assert!(harness.query_by_label("Abbrechen").is_none());
}

/// A session check that answers late leaves the harness settled on the
/// placeholder, so the test's own first step is the login page's first
/// frame. That frame gets the providers' answer between its two passes and
/// is drawn once with the column centred for the card without the button,
/// which then lies 46 px lower than from the next frame on. The wait holds
/// until the button lies still, and the click reaches it (GEL-78).
#[test]
fn the_google_button_takes_a_click_after_a_late_session_check() {
    let _config = TempConfig::new("auth-oidc-late-session");
    let api = FakeApi::start(false, |method, at, _| match (method, at) {
        ("GET", "/auth/session") => {
            std::thread::sleep(std::time::Duration::from_millis(200));
            None
        }
        ("POST", "/auth/oidc/google/start") => Some(Reply::json(
            serde_json::json!({"url": "https://accounts.example/o/auth?x=1"}),
        )),
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/login");
    browser(&harness, false);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    wait_for_label(&mut harness, "Weiter im Browser …");
}

/// The browser comes back with a code: the exchange signs in, and the app
/// goes where the sign-in was headed.
#[test]
fn a_provider_sign_in_signs_in() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-oidc-signed-in");
    let signed_in = std::sync::Arc::new(AtomicBool::new(false));
    let flag = signed_in.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => {
            let start: serde_json::Value = serde_json::from_str(body).expect("body");
            assert_eq!(start["purpose"], "sign_in");
            assert_eq!(start["redirect"], "/settings/profile");
            assert_eq!(
                start["desktop"]["challenge"].as_str().map(str::len),
                Some(43)
            );
            Some(back_to_the_app(body, &"c".repeat(64)))
        }
        ("POST", "/auth/oidc/desktop/exchange") => {
            let exchange: serde_json::Value = serde_json::from_str(body).expect("body");
            assert_eq!(exchange["code"], "c".repeat(64));
            flag.store(true, Ordering::SeqCst);
            Some(Reply::json(serde_json::json!({
                "result": "signed_in", "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false
            })))
        }
        ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
            serde_json::json!({"user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false}),
        )),
        ("GET", "/me") if flag.load(Ordering::SeqCst) => {
            Some(Reply::json(crate::app::testkit::lena()))
        }
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/login?redirect=%2Fsettings%2Fprofile");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    wait_for(&mut harness, "signed in", |h| {
        h.query_by_label("E-Mail-Adresse").is_none() && signed_in.load(Ordering::SeqCst)
    });
    let path = harness
        .state_mut()
        .app()
        .expect("app")
        .nav()
        .location()
        .path
        .clone();
    assert_eq!(path, "/settings/profile");
}

// ------------------------------------------------- sign-in with a passkey

/// `GET /auth/providers` with passkeys and no provider.
fn passkeys(method: &str, at: &str) -> Option<Reply> {
    (method == "GET" && at == "/auth/providers")
        .then(|| Reply::json(serde_json::json!({"providers": [], "passkeys": true})))
}

/// "Mit Passkey anmelden" shows on /login once the server takes passkeys,
/// not on /register, and not from a server that says nothing of them.
#[test]
fn the_passkey_button_shows_when_the_server_takes_passkeys() {
    let _config = TempConfig::new("auth-passkey-button");
    let older = FakeApi::start(false, |method, at, _| {
        (method == "GET" && at == "/auth/providers")
            .then(|| Reply::json(serde_json::json!({"providers": [], "passkeys": false})))
    });
    let mut harness = launcher(&older, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    wait_for(&mut harness, "the question for the providers", |_| {
        older.saw("GET /auth/providers")
    });
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Mit Passkey anmelden").is_none());

    let api = FakeApi::start(false, |method, at, _| passkeys(method, at));
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Mit Passkey anmelden");
    assert_eq!(
        harness
            .get_by_label("Mit Passkey anmelden")
            .accesskit_node()
            .role(),
        Role::Button
    );
    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Mit Passkey anmelden").is_none());
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "Sign in with a passkey");
}

/// The browser gets the web's passkey page with the app's loopback port,
/// state and PKCE challenge; it comes back with a code, the exchange
/// proves it with the verifier and signs in, and the app goes where the
/// sign-in was headed.
#[test]
fn a_passkey_sign_in_runs_through_the_browser() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-passkey-signed-in");
    let signed_in = std::sync::Arc::new(AtomicBool::new(false));
    let exchanged: std::sync::Arc<parking_lot::Mutex<Option<serde_json::Value>>> =
        std::sync::Arc::default();
    let (flag, kept) = (signed_in.clone(), exchanged.clone());
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/passkey/desktop/exchange") => {
            *kept.lock() = Some(serde_json::from_str(body).expect("body"));
            flag.store(true, Ordering::SeqCst);
            Some(Reply::json(serde_json::json!({
                "result": "signed_in", "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false
            })))
        }
        ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
            serde_json::json!({"user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false}),
        )),
        ("GET", "/me") if flag.load(Ordering::SeqCst) => {
            Some(Reply::json(crate::app::testkit::lena()))
        }
        _ => passkeys(method, at),
    });
    let mut harness = launcher(&api, "/login?redirect=%2Fsettings%2Fprofile");
    let opened: std::sync::Arc<parking_lot::Mutex<Vec<String>>> = std::sync::Arc::default();
    let seen = opened.clone();
    super::oidc::set_opener(
        &harness.ctx,
        std::sync::Arc::new(move |url: &str| {
            seen.lock().push(url.to_owned());
            // The page signs in and sends the browser to the app.
            let page = url::Url::parse(url).expect("url");
            let query = |name: &str| {
                page.query_pairs()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.into_owned())
                    .expect(name)
            };
            let back = format!(
                "http://127.0.0.1:{}/callback?state={}&code={}",
                query("port"),
                query("state"),
                "p".repeat(64)
            );
            std::thread::spawn(move || get(&back));
            Ok(())
        }),
    );
    wait_for_label(&mut harness, "Mit Passkey anmelden");
    click(&mut harness, "Mit Passkey anmelden");
    wait_for(&mut harness, "signed in", |h| {
        h.query_by_label("E-Mail-Adresse").is_none() && signed_in.load(Ordering::SeqCst)
    });

    let url = url::Url::parse(&opened.lock()[0]).expect("url");
    assert_eq!(
        url.origin().ascii_serialization(),
        api.origin,
        "the instance's own page"
    );
    assert_eq!(url.path(), "/passkey-sign-in");
    let query: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
    assert!(query["port"].parse::<u16>().expect("port") >= 1024);
    assert_eq!(query["state"].len(), 43);
    let exchange = exchanged.lock().clone().expect("exchanged");
    assert_eq!(exchange["code"], "p".repeat(64));
    let verifier = exchange["verifier"].as_str().expect("verifier");
    assert_eq!(
        query["challenge"],
        gelabber_client::oidc::challenge(verifier)
    );
    let path = harness
        .state_mut()
        .app()
        .expect("app")
        .nav()
        .location()
        .path
        .clone();
    assert_eq!(path, "/settings/profile");
}

/// While the browser has the page the card says what to do there, and
/// "Abbrechen" ends the wait.
#[test]
fn the_passkey_card_waits_for_the_browser_and_can_give_up() {
    let _config = TempConfig::new("auth-passkey-wait");
    let api = FakeApi::start(false, |method, at, _| passkeys(method, at));
    let mut harness = launcher(&api, "/login");
    let opened = browser(&harness, false);
    wait_for_label(&mut harness, "Mit Passkey anmelden");
    click(&mut harness, "Mit Passkey anmelden");
    wait_for_label(&mut harness, "Melde dich im Browser mit deinem Passkey an.");
    wait_for(&mut harness, "the browser", |_| !opened.lock().is_empty());
    assert_eq!(opened.lock().len(), 1);
    assert!(
        harness
            .get_by_label("Weiter im Browser …")
            .accesskit_node()
            .is_disabled()
    );
    click_role_now(&mut harness, Role::Button, "Abbrechen");
    wait_for_label(&mut harness, "Mit Passkey anmelden");
    assert!(
        harness
            .query_by_label("Melde dich im Browser mit deinem Passkey an.")
            .is_none()
    );
}

/// A refused exchange is the form's error, as for a provider.
#[test]
fn a_refused_passkey_exchange_says_why() {
    let _config = TempConfig::new("auth-passkey-refused");
    let api = FakeApi::start(false, |method, at, _| match (method, at) {
        ("POST", "/auth/passkey/desktop/exchange") => Some(Reply::error(410, "token_invalid")),
        _ => passkeys(method, at),
    });
    let mut harness = launcher(&api, "/login");
    super::oidc::set_opener(
        &harness.ctx,
        std::sync::Arc::new(|url: &str| {
            let page = url::Url::parse(url).expect("url");
            let query: std::collections::HashMap<String, String> =
                page.query_pairs().into_owned().collect();
            let back = format!(
                "http://127.0.0.1:{}/callback?state={}&code=x",
                query["port"], query["state"]
            );
            std::thread::spawn(move || get(&back));
            Ok(())
        }),
    );
    wait_for_label(&mut harness, "Mit Passkey anmelden");
    click(&mut harness, "Mit Passkey anmelden");
    wait_for_text(&mut harness, gelabber_i18n::auth::error_token_invalid());
    assert!(api.saw("POST /auth/passkey/desktop/exchange"));
    harness.get_by_label("Mit Passkey anmelden");
}

/// With two-factor sign-in the provider is not enough: the code comes next.
#[test]
fn a_provider_sign_in_goes_on_with_the_code() {
    let _config = TempConfig::new("auth-oidc-code");
    let api = FakeApi::start(false, |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => Some(back_to_the_app(body, &"c".repeat(64))),
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::json(
            serde_json::json!({"result": "mfa_required", "ticket": "e".repeat(64)}),
        )),
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/login");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    wait_for_painted(&mut harness, "Code eingeben");
}

/// A refusal of the exchange is the form's error, in the web's words; an
/// `oidc_error` in the address shows in the same place.
#[test]
fn a_refused_provider_sign_in_says_why() {
    let _config = TempConfig::new("auth-oidc-refused");
    let api = FakeApi::start(false, |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => Some(back_to_the_app(body, &"d".repeat(64))),
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::error(409, "oidc_email_unverified")),
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/login");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    wait_for_text(
        &mut harness,
        "Dein Konto beim Anbieter hat keine bestätigte E-Mail-Adresse, damit kann Gelabber dich nicht anmelden.",
    );
    // The button is back for another try.
    harness.get_by_label("Über Google anmelden");

    let mut harness = launcher(&api, "/login?oidc_error=cancelled");
    wait_for_text(&mut harness, "Anmeldung abgebrochen.");
    let mut harness = launcher(&api, "/register?oidc_error=invitation_required");
    wait_for_text(&mut harness, "Zum Registrieren brauchst du eine Einladung.");
    // An unknown code is not read.
    let mut harness = launcher(&api, "/login?oidc_error=registration_closed");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    harness.run_steps(5);
    assert!(harness.query_by_role(Role::Alert).is_none());
}

/// A first provider sign-in that wants an invitation goes on to /register,
/// which says why, keeping the target and the typed code, as the web's
/// callback sends the browser (`web_failure`).
#[test]
fn a_provider_sign_in_without_an_invitation_goes_to_register() {
    let _config = TempConfig::new("auth-oidc-invitation");
    let api = FakeApi::start(false, |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => Some(back_to_the_app(body, &"f".repeat(64))),
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::status(
            403,
            serde_json::json!({
                "error": "invitation_required",
                "message": "invitation_required",
                "fields": {"invitation": "invitation_required"}
            }),
        )),
        _ => google(method, at),
    });
    for (from, button, to) in [
        (
            "/login?redirect=%2Fsettings%2Fprofile",
            "Über Google anmelden",
            "/register?oidc_error=invitation_required&redirect=/settings/profile",
        ),
        (
            "/register?redirect=%2Finvite%2Fx",
            "Über Google registrieren",
            "/register?oidc_error=invitation_required&redirect=/invite/x",
        ),
    ] {
        let mut harness = launcher(&api, from);
        browser(&harness, true);
        wait_for_label(&mut harness, button);
        click(&mut harness, button);
        wait_for_text(&mut harness, "Zum Registrieren brauchst du eine Einladung.");
        let href = harness
            .state_mut()
            .app()
            .expect("app")
            .nav()
            .location()
            .href();
        assert_eq!(href, to, "from {from}");
    }
}

/// A new account: the name step with the provider's address and name, then
/// `complete` with the flow's verifier signs in.
#[test]
fn a_first_provider_sign_in_picks_its_name() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-oidc-name");
    let code = "e".repeat(64);
    let created = std::sync::Arc::new(AtomicBool::new(false));
    let flag = created.clone();
    let challenge = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let kept = challenge.clone();
    let token = code.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => {
            let start: serde_json::Value = serde_json::from_str(body).expect("body");
            *kept.lock() = start["desktop"]["challenge"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            Some(back_to_the_app(body, &token))
        }
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::json(serde_json::json!({
            "result": "needs_name",
            "provider": {"id": "google", "name": "Google"},
            "email": "neu@example.test", "name": "Neu Ling"
        }))),
        ("POST", "/auth/oidc/pending") => Some(Reply::json(serde_json::json!({
            "provider": {"id": "google", "name": "Google"},
            "email": "neu@example.test", "name": "Neu Ling"
        }))),
        ("POST", "/auth/oidc/complete") => {
            let complete: serde_json::Value = serde_json::from_str(body).expect("body");
            assert_eq!(complete["token"], token);
            assert_eq!(complete["name"], "Neu Ling");
            assert_eq!(complete["username"], "neu.ling");
            // Nothing published, no minimum age (GEL-251).
            assert_eq!(complete["accept_terms"], false);
            assert_eq!(complete["age_confirmed"], false);
            let verifier = complete["verifier"].as_str().unwrap_or_default();
            assert_eq!(
                gelabber_client::oidc::challenge(verifier),
                *kept.lock(),
                "the flow's verifier"
            );
            flag.store(true, Ordering::SeqCst);
            Some(Reply::status(
                201,
                serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "c3", "operator": false, "redirect": null
                }),
            ))
        }
        ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
            serde_json::json!({"user": crate::app::testkit::lena(), "csrf_token": "c3", "operator": false}),
        )),
        ("GET", "/me") if flag.load(Ordering::SeqCst) => {
            Some(Reply::json(crate::app::testkit::lena()))
        }
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/register");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google registrieren");
    click(&mut harness, "Über Google registrieren");
    // The provider's name for the person is the suggestion, in the field
    // "Name" with the hint of /register.
    wait_for(&mut harness, "the name step", |h| painted(h, "Name wählen"));
    assert_eq!(
        input(&harness, "Name").accesskit_node().value().as_deref(),
        Some("Neu Ling")
    );
    assert!(painted(&harness, "Für andere sichtbar."));
    assert_eq!(value(&harness, "Benutzername"), "neu.ling");
    let path = harness
        .state_mut()
        .app()
        .expect("app")
        .nav()
        .location()
        .href();
    assert_eq!(path, "/sign-in/name");
    click_role(&mut harness, Role::Button, "Konto anlegen");
    wait_for(&mut harness, "account created", |h| {
        created.load(Ordering::SeqCst) && !painted(h, "Name wählen")
    });
}

/// The username follows the name until it is edited, and again once it is
/// emptied; what stands in the field is sent (GEL-269).
#[test]
fn register_suggests_a_username_until_it_is_edited() {
    let _config = TempConfig::new("auth-register-username");
    let (api, bodies) = registration("open", mailed);
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    assert_eq!(value(&harness, "Benutzername"), "mira");
    type_into(&mut harness, "Name", " Groß");
    assert_eq!(value(&harness, "Benutzername"), "mira.gross");
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Andere Adresse verwenden");
    assert_eq!(bodies.lock()[0]["name"], "Mira Groß");
    assert_eq!(bodies.lock()[0]["username"], "mira.gross");

    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    type_into(&mut harness, "Benutzername", "_87");
    type_into(&mut harness, "Name", " Groß");
    assert_eq!(value(&harness, "Benutzername"), "mira_87");
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Andere Adresse verwenden");
    assert_eq!(bodies.lock()[1]["username"], "mira_87");

    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, "Name");
    type_into(&mut harness, "Benutzername", "x");
    harness.key_press(egui::Key::Backspace);
    harness.run_steps(2);
    type_into(&mut harness, "Name", "Mira");
    assert_eq!(value(&harness, "Benutzername"), "mira");
}

/// A username someone has is said at its field (GEL-269), and one that
/// cannot be one is not sent at all.
#[test]
fn register_says_what_is_wrong_with_a_username() {
    let _config = TempConfig::new("auth-register-username-taken");
    let (api, bodies) = registration("open", || {
        Reply::status(
            422,
            serde_json::json!({"error": "validation_failed", "message": "validation_failed",
                               "fields": {"username": "taken"}}),
        )
    });
    let error = |h: &egui_kittest::Harness<'_, crate::Launcher>, text: &str| {
        let shown = input(h, "Benutzername").accesskit_node().description();
        shown.as_deref() == Some(text)
    };
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for(&mut harness, "the taken username", |h| {
        error(h, "Dieser Benutzername ist vergeben.")
    });
    type_into(&mut harness, "Benutzername", "..b");
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for(&mut harness, "the two dots", |h| {
        error(
            h,
            "Erlaubt sind a–z, 0–9, _ und . (keine zwei Punkte hintereinander).",
        )
    });
    assert_eq!(bodies.lock().len(), 1, "nothing more was sent");
}

/// The name step's token is gone: the page says the sign-in expired.
#[test]
fn a_dead_name_step_says_the_sign_in_expired() {
    let _config = TempConfig::new("auth-oidc-dead");
    let api = FakeApi::start(false, |method, at, _| {
        (method == "POST" && at == "/auth/oidc/pending").then(|| Reply::error(410, "token_invalid"))
    });
    let mut harness = launcher(&api, &format!("/sign-in/name{LINK}"));
    wait_for_label(&mut harness, "Zur Anmeldung");
    assert!(api.saw("POST /auth/oidc/pending"));
    let api = FakeApi::start(false, |_, _, _| None);
    let mut harness = launcher(&api, "/sign-in/name");
    wait_for_label(&mut harness, "Zur Anmeldung");
    assert!(!api.saw("POST /auth/oidc/pending"));
}

// ------------------------------------------------------------ invitations

/// The stand-in API with `mode` for `GET /auth/registration`; the bodies of
/// `POST /auth/register` land in the returned list, and `answer` replies.
fn registration(
    mode: &'static str,
    answer: fn() -> Reply,
) -> (
    FakeApi,
    std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>,
) {
    let bodies: std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>> = Default::default();
    let seen = bodies.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("GET", "/auth/registration") => Some(Reply::json(serde_json::json!({"mode": mode}))),
        ("POST", "/auth/register") => {
            seen.lock()
                .push(serde_json::from_str(body).unwrap_or_default());
            Some(answer())
        }
        _ => None,
    });
    (api, bodies)
}

fn mailed() -> Reply {
    Reply::status(
        202,
        serde_json::json!({"user": null, "csrf_token": "csrf", "verification_sent": true}),
    )
}

fn fill_account(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) {
    wait_for_label(harness, "Name");
    type_into(harness, "Name", "Mira");
    type_into(harness, "E-Mail-Adresse", "mira@example.test");
    type_into(harness, "Passwort", "parity-pass-123");
}

/// `/register?invitation=`: the field shows, pre-filled, and the code goes
/// with the registration, next to the language.
#[test]
fn an_invitation_link_fills_the_code_and_sends_it() {
    let _config = TempConfig::new("auth-invitation-link");
    let (api, bodies) = registration("open", mailed);
    let mut harness = launcher(&api, "/register?invitation=k7m2p9qrs4tx");
    fill_account(&mut harness);
    assert_eq!(
        input(&harness, "Einladungscode")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("k7m2p9qrs4tx")
    );
    assert!(
        harness
            .query_by_label("Gelabber ist gerade nur mit Einladung offen.")
            .is_none()
    );
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Andere Adresse verwenden");
    let body = bodies.lock()[0].clone();
    assert_eq!(body["invitation"], "k7m2p9qrs4tx");
    assert_eq!(body["locale"], "de");
    assert!(body.get("server_invite").is_none(), "{body}");
}

// ------------------------------------------------------------ consent

/// The stand-in API for `/register` and the name step (GEL-251): `status`
/// for `GET /auth/registration` (the second answer and later: `then`), the
/// legal pages when `pages`; the bodies of `POST /auth/register` and
/// `/auth/oidc/complete` land in the returned list, and `answer` replies.
fn consenting(
    status: serde_json::Value,
    then: serde_json::Value,
    pages: bool,
    answer: fn() -> Reply,
) -> (
    FakeApi,
    std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>,
) {
    let bodies: std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>> = Default::default();
    let seen = bodies.clone();
    let asked = std::sync::atomic::AtomicBool::new(false);
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("GET", "/auth/registration") => {
            let again = asked.swap(true, std::sync::atomic::Ordering::SeqCst);
            Some(Reply::json(if again {
                then.clone()
            } else {
                status.clone()
            }))
        }
        ("GET", "/public-pages.json") if pages => published(method, at, body),
        ("POST", "/auth/oidc/pending") => Some(Reply::json(serde_json::json!({
            "provider": {"id": "google", "name": "Google"},
            "email": "neu@example.test", "name": "Neu Ling"
        }))),
        ("POST", "/auth/register" | "/auth/oidc/complete") => {
            seen.lock()
                .push(serde_json::from_str(body).unwrap_or_default());
            Some(answer())
        }
        _ => None,
    });
    (api, bodies)
}

const AGE: &str = "Ich bin mindestens 16 Jahre alt";
const AGE_UNCONFIRMED: &str = "Bestätige dein Alter, um ein Konto anzulegen.";
const ACCEPTS: &str = "Wenn du ein Konto anlegst, akzeptierst du die ";

fn age_error(harness: &egui_kittest::Harness<'_, crate::Launcher>) -> Option<String> {
    harness
        .query_by_role_and_label(Role::CheckBox, AGE)?
        .accesskit_node()
        .description()
}

/// With `API_MIN_AGE=16` and published pages: the box stops the form until
/// it is ticked, the line links the pages, and the request says both.
#[test]
fn register_asks_for_the_minimum_age_and_accepts_the_published_pages() {
    let _config = TempConfig::new("auth-register-consent");
    let opened = crate::platform::open_testing::Recording::start();
    let status = serde_json::json!({"mode": "open", "min_age": 16});
    let (api, bodies) = consenting(status.clone(), status, true, mailed);
    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, AGE);
    fill_account(&mut harness);
    wait_for(&mut harness, "the accepted pages", |h| painted(h, ACCEPTS));
    click_role(&mut harness, Role::Link, "Datenschutzerklärung");
    harness.run_steps(2);
    assert_eq!(opened.opened(), [format!("{}/de/datenschutz", api.origin)]);

    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for(&mut harness, "the box's error", |h| {
        age_error(h).as_deref() == Some(AGE_UNCONFIRMED)
    });
    assert_eq!(
        crate::app::testkit::focused_label(&harness).as_deref(),
        Some(AGE)
    );
    assert!(bodies.lock().is_empty());

    click_role(&mut harness, Role::CheckBox, AGE);
    wait_for(&mut harness, "the ticked box without its error", |h| {
        h.get_by_role_and_label(Role::CheckBox, AGE)
            .accesskit_node()
            .toggled()
            == Some(egui::accesskit::Toggled::True)
            && age_error(h).is_none()
    });
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Andere Adresse verwenden");
    let body = bodies.lock()[0].clone();
    assert_eq!(body["accept_terms"], true, "{body}");
    assert_eq!(body["age_confirmed"], true, "{body}");
}

/// Nothing published and no minimum age: neither the box nor the line,
/// and the request accepts nothing.
#[test]
fn register_without_pages_or_age_asks_nothing() {
    let _config = TempConfig::new("auth-register-no-consent");
    let status = serde_json::json!({"mode": "open"});
    let (api, bodies) = consenting(status.clone(), status, false, mailed);
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    wait_for(&mut harness, "the public pages and the status", |_| {
        api.saw("GET /public-pages.json") && api.saw("GET /auth/registration")
    });
    harness.run_steps(5);
    assert!(!painted(&harness, ACCEPTS));
    assert!(harness.query_by_role(Role::CheckBox).is_none());
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Andere Adresse verwenden");
    let body = bodies.lock()[0].clone();
    assert_eq!(body["accept_terms"], false, "{body}");
    assert_eq!(body["age_confirmed"], false, "{body}");
}

fn age_required() -> Reply {
    Reply::status(
        422,
        serde_json::json!({"error": "validation_failed", "message": "validation_failed",
                           "fields": {"age_confirmed": "required"}}),
    )
}

/// The operator set a minimum age after the page asked: the refusal asks
/// again, and the box comes up with the error.
#[test]
fn a_minimum_age_set_since_brings_the_box_up() {
    let _config = TempConfig::new("auth-register-age-since");
    let (api, bodies) = consenting(
        serde_json::json!({"mode": "open"}),
        serde_json::json!({"mode": "open", "min_age": 16}),
        false,
        age_required,
    );
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    wait_for(&mut harness, "the status", |_| {
        api.saw("GET /auth/registration")
    });
    harness.run_steps(5);
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for(&mut harness, "the box with its error", |h| {
        age_error(h).as_deref() == Some(AGE_UNCONFIRMED)
    });
    assert_eq!(bodies.lock()[0]["age_confirmed"], false);
}

/// The name step of a provider's first sign-in asks the same.
#[test]
fn the_name_step_asks_for_the_minimum_age_and_accepts_the_pages() {
    let _config = TempConfig::new("auth-oidc-name-consent");
    let status = serde_json::json!({"mode": "open", "min_age": 16});
    let (api, bodies) = consenting(status.clone(), status, true, || {
        Reply::error(429, "rate_limited")
    });
    let mut harness = launcher(&api, &format!("/sign-in/name{LINK}"));
    wait_for_label(&mut harness, AGE);
    wait_for(&mut harness, "the accepted pages", |h| painted(h, ACCEPTS));
    click_role(&mut harness, Role::Button, "Konto anlegen");
    wait_for(&mut harness, "the box's error", |h| {
        age_error(h).as_deref() == Some(AGE_UNCONFIRMED)
    });
    assert!(bodies.lock().is_empty());
    click_role(&mut harness, Role::CheckBox, AGE);
    click_role(&mut harness, Role::Button, "Konto anlegen");
    wait_for(&mut harness, "the request", |_| !bodies.lock().is_empty());
    let body = bodies.lock()[0].clone();
    assert_eq!(body["accept_terms"], true, "{body}");
    assert_eq!(body["age_confirmed"], true, "{body}");
}

/// Invitation-only without a code: the line above the heading, the field,
/// and no request while it is empty.
#[test]
fn an_invitation_only_instance_asks_for_a_code() {
    let _config = TempConfig::new("auth-invitation-only");
    let (api, bodies) = registration("invitation", mailed);
    let mut harness = launcher(&api, "/register");
    wait_for_label(&mut harness, "Gelabber ist gerade nur mit Einladung offen.");
    fill_account(&mut harness);
    click_role(&mut harness, Role::Button, "Registrieren");
    // The field's own error takes the focus (its copy: rules.rs tests).
    wait_for(&mut harness, "the code field's error", |h| {
        crate::app::testkit::focused_label(h).as_deref() == Some("Einladungscode")
    });
    assert!(bodies.lock().is_empty());
    type_into(&mut harness, "Einladungscode", " abc123 ");
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Andere Adresse verwenden");
    assert_eq!(bodies.lock()[0]["invitation"], "abc123");
}

/// Following a server invite on an invitation-only instance: no field, no
/// line, the invite's code goes along, and a refusal is the form's line.
#[test]
fn a_server_invite_admits_without_the_field() {
    let _config = TempConfig::new("auth-invitation-server");
    let (api, bodies) = registration("invitation", || {
        Reply::status(
            410,
            serde_json::json!({"error": "invitation_invalid", "message": "x",
                               "fields": {"invitation": "invalid"}}),
        )
    });
    let mut harness = launcher(&api, "/register?redirect=%2Finvite%2Fabc123");
    fill_account(&mut harness);
    harness.run_steps(5);
    assert!(
        harness
            .query_all_by_label("Einladungscode")
            .next()
            .is_none()
    );
    assert!(
        harness
            .query_by_label("Gelabber ist gerade nur mit Einladung offen.")
            .is_none()
    );
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_text(
        &mut harness,
        "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.",
    );
    let body = bodies.lock()[0].clone();
    assert_eq!(body["server_invite"], "abc123");
    assert!(body.get("invitation").is_none(), "{body}");
    assert!(
        harness
            .query_all_by_label("Einladungscode")
            .next()
            .is_none()
    );
}

/// An open instance that asks for a code after all brings the field up,
/// with the API's message under it.
#[test]
fn a_refusal_for_a_code_brings_the_field_up() {
    let _config = TempConfig::new("auth-invitation-asked");
    let (api, _) = registration("open", || {
        Reply::status(
            403,
            serde_json::json!({"error": "invitation_required", "message": "x",
                               "fields": {"invitation": "required"}}),
        )
    });
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    assert!(
        harness
            .query_all_by_label("Einladungscode")
            .next()
            .is_none()
    );
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Einladungscode");
    wait_for(&mut harness, "the code field's error", |h| {
        crate::app::testkit::focused_label(h).as_deref() == Some("Einladungscode")
    });
}

/// The sign-in page says why the session ended (GEL-83), like the web's.
#[test]
fn the_login_page_says_why_the_session_ended() {
    let _config = TempConfig::new("auth-session-ended");
    let api = FakeApi::start(false, |_, _, _| None);
    for (reason, text) in [
        ("expired", "Sitzung abgelaufen. Melde dich erneut an."),
        (
            "signed_out",
            "Du wurdest auf einem anderen Gerät abgemeldet. Melde dich erneut an.",
        ),
        (
            "password_changed",
            "Dein Passwort wurde geändert. Melde dich mit dem neuen Passwort an.",
        ),
        ("disabled", "Dein Konto wurde vom Betreiber gesperrt."),
        ("deleted", "Dein Konto wurde gelöscht."),
        (
            "deactivated",
            "Dein Konto ist deaktiviert. Melde dich an, um es wiederherzustellen.",
        ),
    ] {
        let mut harness = launcher(&api, &format!("/login?reason={reason}"));
        wait_for_label(&mut harness, "E-Mail-Adresse");
        wait_for_label(&mut harness, text);
    }
}

/// Signs in to an account the operator disabled; `extra` goes into the
/// refusal's body.
fn sign_in_disabled(
    name: &str,
    extra: serde_json::Value,
) -> (
    TempConfig,
    FakeApi,
    egui_kittest::Harness<'static, crate::Launcher>,
) {
    let config = TempConfig::new(name);
    let api = FakeApi::start(false, move |method, at, _| {
        (method == "POST" && at == "/auth/login").then(|| {
            let mut body = serde_json::json!({"error": "account_disabled", "message": "x"});
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            Reply::status(403, body)
        })
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Anmelden");
    wait_for_text(&mut harness, "Dieses Konto ist gesperrt.");
    (config, api, harness)
}

/// A disabled account reads why, until when, whom to contact (a link to
/// the address) and how to ask for a review under the refusal (GEL-176).
#[test]
fn a_disabled_account_reads_the_reason_the_end_and_whom_to_contact() {
    use chrono::{Local, Timelike};
    let until: chrono::DateTime<chrono::Utc> = "2027-01-31T12:00:00Z".parse().unwrap();
    let (_config, _api, mut harness) = sign_in_disabled(
        "auth-account-disabled-measure",
        serde_json::json!({"reason": "Spam in vielen Servern",
            "until": "2027-01-31T12:00:00Z", "contact": "mailto:abuse@example.org"}),
    );
    let local = until.with_timezone(&Local);
    let end = format!(
        "Bis 31. Januar 2027 um {:02}:{:02}",
        local.hour(),
        local.minute()
    );
    for line in [
        "Grund: Spam in vielen Servern",
        end.as_str(),
        "Wende dich an den Betreiber: abuse@example.org",
        "Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.",
    ] {
        harness.get_by_label(line);
    }
    let recording = crate::platform::open_testing::Recording::start();
    click_role(&mut harness, Role::Link, "abuse@example.org");
    assert_eq!(recording.opened(), ["mailto:abuse@example.org"]);
    // Typing again puts the refusal away, and its lines with it.
    type_into(&mut harness, "Passwort", "x");
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label_contains("Wende dich an den Betreiber")
            .is_none()
    );
}

/// Without a contact the line points to the instance's imprint; without
/// a reason or an end those lines are left out.
#[test]
fn a_disabled_account_without_a_contact_is_pointed_to_the_imprint() {
    let (_config, api, mut harness) = sign_in_disabled(
        "auth-account-disabled-imprint",
        serde_json::json!({"reason": "Spam"}),
    );
    harness.get_by_label("Wende dich an den Betreiber: Impressum");
    assert!(harness.query_by_label_contains("Bis ").is_none());
    let recording = crate::platform::open_testing::Recording::start();
    click_role(&mut harness, Role::Link, "Impressum");
    assert_eq!(recording.opened(), [format!("{}/de/impressum", api.origin)]);
}

/// A disabled account's sign-in says so (`account_disabled`); without a
/// reason, end or contact no lines follow (GEL-176).
#[test]
fn a_disabled_account_is_told_at_sign_in() {
    let (_config, _api, harness) = sign_in_disabled("auth-account-disabled", serde_json::json!({}));
    for line in ["Grund:", "Wende dich an den Betreiber", "Überprüfung"] {
        assert!(harness.query_by_label_contains(line).is_none(), "{line}");
    }
}

/// `confirmationHelpReason`: only with account mail, for the two refusals;
/// the page's own refusal replaces the provider's.
#[test]
fn the_confirmation_help_follows_the_refusal() {
    use super::login::{HelpReason, help_reason};
    let mail = Some(true);
    assert_eq!(
        help_reason(Some("email_unverified"), None, mail),
        Some(HelpReason::EmailUnverified)
    );
    for code in ["oidc_account_unverified", "account_unverified"] {
        assert_eq!(
            help_reason(Some(code), None, mail),
            Some(HelpReason::Provider)
        );
    }
    assert_eq!(
        help_reason(None, Some("account_unverified"), mail),
        Some(HelpReason::Provider)
    );
    assert_eq!(
        help_reason(
            Some("invalid_credentials"),
            Some("account_unverified"),
            mail
        ),
        None
    );
    assert_eq!(help_reason(None, Some("cancelled"), mail), None);
    for mail in [Some(false), None] {
        assert_eq!(help_reason(Some("email_unverified"), None, mail), None);
        assert_eq!(help_reason(None, Some("account_unverified"), mail), None);
    }
}

/// GEL-40: the stand-in API with the resend route, keeping its bodies.
fn resend_api(
    login: Option<&'static str>,
) -> (FakeApi, std::sync::Arc<parking_lot::Mutex<Vec<String>>>) {
    let bodies: std::sync::Arc<parking_lot::Mutex<Vec<String>>> = Default::default();
    let kept = bodies.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/verify-email/resend") => {
            kept.lock().push(body.to_owned());
            Some(Reply::status(202, serde_json::json!({})))
        }
        ("POST", "/auth/login") => login.map(|code| Reply::error(403, code)),
        _ => None,
    });
    (api, bodies)
}

/// A provider found an account whose address was never confirmed: the
/// page says how to confirm it, sends the link to the typed address, and
/// offers a new password, as the web's `ConfirmationHelp`.
#[test]
fn an_unconfirmed_address_gets_its_link_after_a_provider_refused() {
    let _config = TempConfig::new("auth-confirm-help-provider");
    let (api, bodies) = resend_api(None);
    let mut harness = launcher(&api, "/login?oidc_error=account_unverified");
    wait_for_text(
        &mut harness,
        "Bestätige sie, dann klappt auch die Anmeldung über den Anbieter.",
    );
    assert!(
        harness
            .query_by_label_contains("Einstellungen → Sicherheit")
            .is_none()
    );
    wait_for_text(
        &mut harness,
        "Wir schicken dir einen Bestätigungslink an die Adresse oben.",
    );

    // Without an address focus moves to the field and nothing is sent.
    click_role(&mut harness, Role::Button, "Bestätigungsmail senden");
    wait_for(&mut harness, "focus on the address", |h| {
        crate::app::testkit::focused_label(h).as_deref() == Some("E-Mail-Adresse")
    });
    assert!(!api.saw("POST /auth/verify-email/resend"));

    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    click_role(&mut harness, Role::Button, "Bestätigungsmail senden");
    wait_for_text(
        &mut harness,
        "Falls zu dieser Adresse ein unbestätigtes Konto gehört, ist ein Link unterwegs.",
    );
    let sent: serde_json::Value = serde_json::from_str(&bodies.lock()[0]).expect("body");
    assert_eq!(sent, serde_json::json!({"email": "lena@example.test"}));
    // Once a minute.
    let button = harness.get_by_label_contains("Erneut senden (");
    assert!(button.accesskit_node().is_disabled());

    // The way to a new password, with the address.
    click_role(&mut harness, Role::Button, "Passwort vergessen?");
    wait_for(&mut harness, "the reset page", |h| {
        h.query_by_label("Link schicken").is_some()
    });
}

/// A password sign-in of such an account sent a link already; the page
/// offers another once a minute has passed.
#[test]
fn a_refused_password_sign_in_offers_the_link_again() {
    let _config = TempConfig::new("auth-confirm-help-login");
    let (api, _bodies) = resend_api(Some("email_unverified"));
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Anmelden");
    wait_for_text(&mut harness, "Bitte bestätige zuerst deine E-Mail-Adresse.");
    wait_for_text(
        &mut harness,
        "Keine Mail erhalten? Prüfe den Spam-Ordner oder sende den Link erneut.",
    );
    let button = harness.get_by_label_contains("Erneut senden (");
    assert_eq!(button.accesskit_node().role(), Role::Button);
    assert!(button.accesskit_node().is_disabled());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Passwort vergessen?")
            .is_none()
    );
}

/// The invite page of a signed-in Lena on `api` whose preview answers
/// `preview` and whose join answers `join`.
fn invite_page(
    preview: impl Fn() -> Reply + Send + Sync + 'static,
    join: impl Fn() -> Reply + Send + Sync + 'static,
) -> FakeApi {
    FakeApi::start(true, move |method, at, _| match (method, at) {
        ("GET", "/invites/k7xm2pqrstuv") => Some(preview()),
        ("POST", "/invites/k7xm2pqrstuv/join") => Some(join()),
        _ => None,
    })
}

fn blocked() -> Reply {
    Reply::error(403, "server_blocked")
}

/// Whether the last frame painted a text that contains `text`: the result
/// lines of the auth cards are painted, not in the accessibility tree.
pub(crate) fn painted(harness: &egui_kittest::Harness<'_, crate::Launcher>, text: &str) -> bool {
    fn walk(shape: &egui::Shape, text: &str) -> bool {
        match shape {
            egui::Shape::Text(t) => t.galley.text().contains(text),
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| walk(s, text)),
            _ => false,
        }
    }
    harness
        .output()
        .shapes
        .iter()
        .any(|clipped| walk(&clipped.shape, text))
}

/// `DeadInvite` for a server the operator blocked: its reason, the way to
/// the servers, and neither a retry nor a new link to ask for.
fn assert_blocked_invite(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) {
    wait_for(harness, "the dead invite", |h| {
        painted(h, "Dieser Server wurde vom Betreiber gesperrt.")
            && h.query_by_label("Beitreten").is_none()
    });
    assert!(painted(harness, "Einladung nicht nutzbar"));
    assert!(!painted(harness, "Frag nach einem neuen Link."));
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Zu deinen Servern")
            .is_some()
    );
    assert!(harness.query_by_label("Erneut versuchen").is_none());
}

/// A blocked server is a dead invite when the preview says so (GEL-86).
#[test]
fn a_blocked_server_on_preview_is_a_dead_invite() {
    let _config = TempConfig::new("auth-invite-blocked-preview");
    let api = invite_page(blocked, blocked);
    let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
    assert_blocked_invite(&mut harness);
}

/// … and when the block lands between the preview and the join.
#[test]
fn a_blocked_server_on_join_is_a_dead_invite() {
    let _config = TempConfig::new("auth-invite-blocked-join");
    let api = invite_page(
        || {
            Reply::json(serde_json::json!({
                "code": "k7xm2pqrstuv",
                "server": {"id": "s1", "name": "Spieleabend", "member_count": 3},
                "expires_at": null,
                "member": false,
            }))
        },
        blocked,
    );
    let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
    wait_for_label(&mut harness, "Beitreten");
    click_role(&mut harness, Role::Button, "Beitreten");
    assert_blocked_invite(&mut harness);
}

/// The other dead answers keep no retry either.
#[test]
fn a_dead_invite_offers_no_retry() {
    for (code, status) in [("not_found", 404), ("invite_invalid", 410), ("banned", 403)] {
        let _config = TempConfig::new(&format!("auth-invite-dead-{code}"));
        let answer = move || Reply::error(status, code);
        let api = invite_page(answer, answer);
        let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
        wait_for(&mut harness, "the dead invite", |h| {
            painted(h, "Einladung nicht nutzbar") || painted(h, "Kein Zutritt")
        });
        assert!(
            harness.query_by_label("Erneut versuchen").is_none(),
            "{code}"
        );
    }
}

/// GEL-157: a server that pauses joins says so on the invite page, and
/// "Erneut versuchen" stays: the pause ends.
#[test]
fn a_paused_server_says_it_takes_no_one_now() {
    let _config = TempConfig::new("auth-invite-joins-paused");
    let answer = || Reply::error(403, "joins_paused");
    let api = invite_page(answer, answer);
    let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
    wait_for(&mut harness, "the paused invite", |h| {
        painted(h, "Beitritt gerade pausiert")
    });
    assert!(painted(
        &harness,
        "Dieser Server nimmt gerade keine neuen Mitglieder auf."
    ));
    assert!(harness.query_by_label("Erneut versuchen").is_some());
}

/// A banned account sees why, when the ban has a reason, and that only
/// the server's moderators can lift it; no new link to ask for (GEL-118).
#[test]
fn a_banned_account_sees_the_reason_and_who_can_lift_the_ban() {
    for reason in [Some("Spam im Chat"), None] {
        let _config = TempConfig::new("auth-invite-banned-reason");
        let answer = move || {
            let mut body = serde_json::json!({"error": "banned", "message": "banned"});
            if let Some(reason) = reason {
                body["reason"] = reason.into();
            }
            Reply::status(403, body)
        };
        let api = invite_page(answer, answer);
        let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
        let lift = "Nur die Moderatoren dieses Servers können die Sperre aufheben.";
        wait_for(&mut harness, "the banned invite", |h| painted(h, lift));
        assert!(painted(&harness, "Kein Zutritt"));
        assert!(painted(&harness, "Du bist auf diesem Server gesperrt."));
        assert!(!painted(&harness, "Frag nach einem neuen Link."));
        match reason {
            Some(_) => assert!(painted(&harness, "Grund: Spam im Chat")),
            None => assert!(!painted(&harness, "Grund:")),
        }
    }
}

/// GEL-153: a link into a server that approves new members leads to a
/// request with the server's question, which can be withdrawn; a decline
/// says when to ask again, and an acceptance leads to the server.
#[test]
fn an_invite_that_needs_approval_sends_a_request() {
    use serde_json::{Value, json};
    const ASK: &str = "Beitritt anfragen";
    const QUESTION: &str = "Woher kennst du uns?";
    const SERVER: &str = "00000000-0000-4000-8000-0000000000e1";
    let _config = TempConfig::new("auth-invite-approval");
    let state = std::sync::Arc::new(parking_lot::Mutex::new((Value::Null, false)));
    let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let (held, log) = (state.clone(), sent.clone());
    let api = FakeApi::start(true, move |method, at, body| {
        let mut held = held.lock();
        match (method, at) {
            ("GET", "/invites/k7xm2pqrstuv") => {
                let approval = json!({"request_prompt": QUESTION, "message_required": true,
                    "request": held.0, "retry_at": "2026-12-29T12:00:00Z"});
                Some(Reply::json(json!({
                    "code": "k7xm2pqrstuv",
                    "server": {"id": SERVER, "name": "Spieleabend", "member_count": 3},
                    "expires_at": null, "member": held.1,
                    "approval": if held.1 { Value::Null } else { approval },
                })))
            }
            ("POST", "/invites/k7xm2pqrstuv/request") => {
                log.lock().push(body.to_owned());
                held.0 = json!("pending");
                Some(Reply::status(201, json!({"request": "pending"})))
            }
            ("DELETE", at) if at == format!("/users/me/join-requests/{SERVER}") => {
                held.0 = Value::Null;
                Some(Reply::status(204, Value::Null))
            }
            _ => None,
        }
    });
    let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
    wait_for_label(&mut harness, ASK);
    assert!(harness.query_by_label("Beitreten").is_none());
    // The question wants an answer.
    click_role(&mut harness, Role::Button, ASK);
    harness.run_steps(2);
    assert!(sent.lock().is_empty());
    input(&harness, QUESTION).focus();
    harness.run_steps(2);
    input(&harness, QUESTION).type_text(" Von Mia. ");
    harness.run_steps(2);
    click_role(&mut harness, Role::Button, ASK);
    wait_for_label(&mut harness, "Deine Anfrage wartet auf eine Antwort.");
    assert_eq!(*sent.lock(), [r#"{"message":"Von Mia."}"#]);
    assert!(!api.saw("POST /invites/k7xm2pqrstuv/join"));

    click_role(&mut harness, Role::Button, "Anfrage zurückziehen");
    wait_for_label(&mut harness, ASK);

    // What the gateway's `jd` and `jn` do.
    state.lock().0 = json!("declined");
    crate::screens::discover::requests_changed(&harness.ctx);
    wait_for_text(&mut harness, "Nicht angenommen. Du kannst ab dem 29.");
    assert!(harness.query_by_label(ASK).is_none());
    state.lock().1 = true;
    crate::screens::discover::requests_changed(&harness.ctx);
    wait_for_label(&mut harness, "Zum Server");
}

/// GEL-153: the approval was switched on after the page was opened.
#[test]
fn a_join_that_needs_approval_by_now_turns_into_a_request() {
    let _config = TempConfig::new("auth-invite-approval-since");
    let on = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (now, set) = (on.clone(), on);
    let api = invite_page(
        move || {
            let on = now.load(std::sync::atomic::Ordering::SeqCst);
            let approval = serde_json::json!({"request_prompt": null, "message_required": false,
                "request": null, "retry_at": null});
            Reply::json(serde_json::json!({
                "code": "k7xm2pqrstuv",
                "server": {"id": "s1", "name": "Spieleabend", "member_count": 3},
                "expires_at": null,
                "member": false,
                "approval": on.then_some(approval),
            }))
        },
        move || {
            set.store(true, std::sync::atomic::Ordering::SeqCst);
            Reply::error(409, "join_request_required")
        },
    );
    let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
    wait_for_label(&mut harness, "Beitreten");
    click_role(&mut harness, Role::Button, "Beitreten");
    wait_for_label(&mut harness, "Beitritt anfragen");
}

/// The invite page without a session (GEL-123), whose public preview
/// answers `preview`.
fn signed_out_invite(
    preview: impl Fn() -> Reply + Send + Sync + 'static,
) -> (FakeApi, egui_kittest::Harness<'static, crate::Launcher>) {
    let api = FakeApi::start(false, move |method, at, _| match (method, at) {
        ("GET", "/invites/k7xm2pqrstuv/public") => Some(preview()),
        _ => None,
    });
    let harness = launcher(&api, "/invite/k7xm2pqrstuv");
    (api, harness)
}

/// Where the app is, with the invite it leads back to.
fn way_back(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) -> (String, Option<String>) {
    let app = harness.state_mut().app().expect("app");
    let location = app.nav().location();
    (location.path.clone(), location.redirect())
}

/// Signed out the invite shows its server, and both ways to an account lead
/// back to it.
#[test]
fn a_signed_out_invite_shows_the_server_and_leads_back_to_it() {
    for (button, page) in [
        ("Konto anlegen und beitreten", "/register"),
        ("Anmelden", "/login"),
    ] {
        let _config = TempConfig::new("auth-invite-signed-out");
        let (api, mut harness) = signed_out_invite(|| {
            Reply::json(serde_json::json!({
                "code": "k7xm2pqrstuv",
                "server": {"name": "Spieleabend", "icon_url": null, "member_count": 3},
                "expires_at": null,
            }))
        });
        wait_for_label(&mut harness, button);
        assert!(painted(&harness, "Spieleabend"));
        assert!(painted(&harness, "3 Mitglieder"));
        assert!(harness.query_by_label("Beitreten").is_none());
        assert!(!api.saw("GET /invites/k7xm2pqrstuv"));
        click_role(&mut harness, Role::Button, button);
        wait_for_path(&mut harness, page);
        let back = Some("/invite/k7xm2pqrstuv".to_owned());
        assert_eq!(way_back(&mut harness), (page.to_owned(), back));
    }
}

/// GEL-153: without a session the page says that the account will ask.
#[test]
fn a_signed_out_invite_says_that_it_needs_approval() {
    let _config = TempConfig::new("auth-invite-signed-out-approval");
    let (_api, mut harness) = signed_out_invite(|| {
        Reply::json(serde_json::json!({
            "code": "k7xm2pqrstuv",
            "server": {"name": "Spieleabend", "icon_url": null, "member_count": 3},
            "expires_at": null, "needs_approval": true,
        }))
    });
    wait_for_label(&mut harness, "Konto anlegen und Beitritt anfragen");
    assert!(painted(&harness, "Neue Mitglieder brauchen eine Freigabe."));
}

/// GEL-130: the banner, read through the invite's own address without a
/// session, lies over the card's width; the description is under the name.
#[test]
fn an_invite_shows_the_banner_and_the_description() {
    let _config = TempConfig::new("auth-invite-banner");
    let api = FakeApi::start(false, move |method, at, _| match (method, at) {
        ("GET", "/invites/k7xm2pqrstuv/public") => Some(Reply::json(serde_json::json!({
            "code": "k7xm2pqrstuv",
            "server": {
                "name": "Spieleabend", "icon_url": null, "member_count": 3,
                "banner_url": "/api/invites/k7xm2pqrstuv/public/banner",
                "description": "Jeden Freitag ein Spiel.",
            },
            "expires_at": null,
        }))),
        ("GET", "/invites/k7xm2pqrstuv/public/banner") => {
            let green = image::RgbaImage::from_pixel(96, 32, image::Rgba([0, 200, 0, 255]));
            let mut png = std::io::Cursor::new(Vec::new());
            green
                .write_to(&mut png, image::ImageFormat::Png)
                .expect("png");
            Some(Reply::file(png.into_inner()))
        }
        _ => None,
    });
    let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
    let join = "Konto anlegen und beitreten";
    wait_for_label(&mut harness, join);
    crate::app::testkit::wait_until_idle(&mut harness);
    assert!(painted(&harness, "Jeden Freitag ein Spiel."));
    let button = harness.get_by_label(join).rect();
    let image = harness.render().expect("render");
    // Left of the tile, over the button, which is as wide as the banner.
    let x = button.left() as u32 + 20;
    let green = (0..button.top() as u32)
        .filter(|y| image.get_pixel(x, *y).0[..3] == [0, 200, 0])
        .count() as f32;
    assert!((green - button.width() / 3.0).abs() < 3.0, "{green}");
}

#[test]
fn a_dead_invite_says_so_without_a_session() {
    let _config = TempConfig::new("auth-invite-signed-out-dead");
    let (_api, mut harness) = signed_out_invite(|| Reply::error(410, "invite_invalid"));
    wait_for_label(&mut harness, "Zur Anmeldung");
    assert!(painted(&harness, "Einladung nicht nutzbar"));
    assert!(painted(
        &harness,
        "Dieser Einladungslink ist falsch, abgelaufen oder aufgebraucht."
    ));
    assert!(harness.query_by_label("Erneut versuchen").is_none());
}

#[test]
fn a_paused_server_says_so_without_a_session() {
    let _config = TempConfig::new("auth-invite-signed-out-paused");
    let (_api, mut harness) = signed_out_invite(|| Reply::error(403, "joins_paused"));
    wait_for_label(&mut harness, "Erneut versuchen");
    assert!(painted(&harness, "Beitritt gerade pausiert"));
    assert!(!painted(&harness, "Spieleabend"));
}

/// Before sign-in: "Deutsch · English" under the card (GEL-246).
mod language_switch {
    use std::sync::{Arc, Mutex};

    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::Locale;

    use super::type_into;
    use crate::app::testkit::{
        FakeApi, Reply, click_role, launcher, lena, wait_for, wait_for_label,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::prefs;

    fn pressed(harness: &egui_kittest::Harness<'_, crate::Launcher>, name: &str) -> bool {
        harness
            .get_by_role_and_label(Role::Button, name)
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    }

    /// The page changes at once, and the next start shows it too.
    #[test]
    fn switches_the_sign_in_page_and_remembers_it() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("auth-language-switch");
        let api = FakeApi::start(false, |_, _, _| None);
        let mut harness = launcher(&api, "/login");
        wait_for_label(&mut harness, "Sprache");
        assert!(pressed(&harness, "Deutsch"));
        assert!(!pressed(&harness, "English"));

        click_role(&mut harness, Role::Button, "English");

        wait_for_label(&mut harness, "Sign in");
        assert_eq!(gelabber_i18n::get(), Locale::En);
        assert!(pressed(&harness, "English"));
        assert!(harness.query_by_label("Language").is_some());
        // The prefs file is written off the UI thread.
        assert!(crate::platform::paths::flush(
            std::time::Duration::from_secs(5)
        ));
        assert_eq!(prefs::stored_locale(), Some(Locale::En));
        assert!(!api.saw("PUT /me/locale"), "no account to save it with");
    }

    /// A registration after the switch creates the account in English.
    #[test]
    fn a_new_account_takes_the_chosen_language() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("auth-language-register");
        let sent = Arc::new(Mutex::new(None::<serde_json::Value>));
        let seen = sent.clone();
        let api = FakeApi::start(false, move |method, path, body| {
            if method == "POST" && path == "/auth/register" {
                *seen.lock().unwrap() = serde_json::from_str(body).ok();
                return Some(Reply::error(429, "rate_limited"));
            }
            None
        });
        let mut harness = launcher(&api, "/register");
        wait_for_label(&mut harness, "Sprache");
        click_role(&mut harness, Role::Button, "English");
        wait_for_label(&mut harness, "Register");
        type_into(&mut harness, "Name", "Lena");
        type_into(&mut harness, "Email address", "lena@example.test");
        type_into(&mut harness, "Password", "parity-pass-123");
        click_role(&mut harness, Role::Button, "Register");
        wait_for(&mut harness, "the registration", |_| {
            sent.lock().unwrap().is_some()
        });
        assert_eq!(sent.lock().unwrap().as_ref().unwrap()["locale"], "en");
    }

    /// Signed in, as on an invite, it is the account's language.
    #[test]
    fn signed_in_it_saves_the_account_language() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("auth-language-account");
        let user = lena();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(
                serde_json::json!({"user": user, "csrf_token": "csrf", "operator": false}),
            )),
            ("GET", "/invites/k7xm2pqrstuv") => Some(Reply::json(serde_json::json!({
                "code": "k7xm2pqrstuv",
                "server": {"id": "s1", "name": "Spieleabend", "member_count": 3},
                "expires_at": null,
                "member": false,
            }))),
            ("PUT", "/me/locale") => {
                let body: serde_json::Value = serde_json::from_str(body).unwrap();
                Some(Reply::json(serde_json::json!({"locale": body["locale"]})))
            }
            _ => None,
        });
        let mut harness = launcher(&api, "/invite/k7xm2pqrstuv");
        wait_for_label(&mut harness, "Beitreten");
        click_role(&mut harness, Role::Button, "English");
        wait_for(&mut harness, "the save", |_| api.saw("PUT /me/locale"));
        wait_for_label(&mut harness, "Join");
        assert_eq!(gelabber_i18n::get(), Locale::En);
    }
}

/// An address the app does not know (GEL-246).
mod not_found {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use super::painted;
    use crate::app::testkit::{FakeApi, click_role, launcher, wait_for, wait_for_label};
    use crate::platform::paths::testing::TempConfig;

    #[test]
    fn says_why_and_goes_back_to_the_page_before() {
        let _config = TempConfig::new("auth-not-found-back");
        let api = FakeApi::start(false, |_, _, _| None);
        let mut harness = launcher(&api, "/login");
        wait_for_label(&mut harness, "Passwort");
        harness
            .state_mut()
            .app()
            .expect("the app")
            .navigate("/gibt-es-nicht");
        wait_for_label(&mut harness, "Zurück");
        assert!(painted(
            &harness,
            "Vielleicht ist der Link alt oder vertippt."
        ));
        click_role(&mut harness, Role::Link, "Zurück");
        wait_for_label(&mut harness, "Passwort");
    }

    #[test]
    fn offers_only_the_start_page_without_a_page_before() {
        let _config = TempConfig::new("auth-not-found-start");
        let api = FakeApi::start(false, |_, _, _| None);
        let mut harness = launcher(&api, "/gibt-es-nicht");
        wait_for_label(&mut harness, "Zur Startseite");
        assert!(harness.query_by_label("Zurück").is_none());
        click_role(&mut harness, Role::Link, "Zur Startseite");
        wait_for(&mut harness, "the start page", |h| {
            h.query_by_label("Zur Startseite").is_none()
        });
    }
}

// ------------------------------------------------------------- GEL-243

/// Where the app is now, as `path?query`.
fn href(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) -> String {
    harness
        .state_mut()
        .app()
        .expect("app")
        .nav()
        .location()
        .href()
}

/// "Link erneut senden" on the forgot-password card too, once its minute
/// is over.
#[test]
fn both_resend_buttons_say_send_link_again() {
    let _config = TempConfig::new("auth-forgot-resend");
    let api = FakeApi::start(false, |method, at, _| {
        (method == "POST" && at == "/auth/password-reset")
            .then(|| Reply::status(202, serde_json::json!({})))
    });
    let mut harness = launcher(&api, "/forgot-password");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    click_role(&mut harness, Role::Button, "Link schicken");
    wait_for_text(&mut harness, "Erneut senden (");
    harness.input_mut().time = Some(100_000.0);
    wait_for_label(&mut harness, "Link erneut senden");
    assert_eq!(
        harness
            .get_by_label("Link erneut senden")
            .accesskit_node()
            .role(),
        Role::Button
    );
}

/// The exchange refuses an account whose address was never confirmed and
/// names the provider's address: the app goes to /login, as the web's
/// callback does, with the address in the field, and the help sends the
/// link there at once.
#[test]
fn a_provider_refusal_fills_in_the_providers_address() {
    let _config = TempConfig::new("auth-oidc-unverified-address");
    let resent: std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>> = Default::default();
    let kept = resent.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => Some(back_to_the_app(body, &"a".repeat(64))),
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::status(
            409,
            serde_json::json!({
                "error": "oidc_account_unverified",
                "message": "x",
                "email": "neu+google@example.test"
            }),
        )),
        ("POST", "/auth/verify-email/resend") => {
            kept.lock().push(serde_json::from_str(body).expect("body"));
            Some(Reply::status(202, serde_json::json!({})))
        }
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/register?redirect=%2Fsettings%2Fprofile");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google registrieren");
    click(&mut harness, "Über Google registrieren");
    wait_for_label(&mut harness, "Bestätigungsmail senden");
    assert_eq!(
        href(&mut harness),
        "/login?oidc_error=account_unverified&email=neu%2Bgoogle%40example.test&redirect=/settings/profile"
    );
    assert_eq!(
        input(&harness, "E-Mail-Adresse")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("neu+google@example.test")
    );
    wait_for_text(
        &mut harness,
        "Wir schicken dir einen Bestätigungslink an die Adresse oben.",
    );
    click_role(&mut harness, Role::Button, "Bestätigungsmail senden");
    wait_for_text(
        &mut harness,
        "Falls zu dieser Adresse ein unbestätigtes Konto gehört, ist ein Link unterwegs.",
    );
    assert_eq!(
        resent.lock().as_slice(),
        [serde_json::json!({"email": "neu+google@example.test"})]
    );
}

/// The stand-in API for a reset that answers `providers_removed`.
fn reset_api(providers_removed: u64) -> FakeApi {
    use std::sync::atomic::{AtomicBool, Ordering};
    let done = std::sync::Arc::new(AtomicBool::new(false));
    FakeApi::start(false, move |method, at, _| match (method, at) {
        ("POST", "/auth/password-reset/confirm") => {
            done.store(true, Ordering::SeqCst);
            Some(Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false,
                "providers_removed": providers_removed
            })))
        }
        ("GET", "/auth/session") if done.load(Ordering::SeqCst) => Some(Reply::json(
            serde_json::json!({"user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false}),
        )),
        ("GET", "/me") if done.load(Ordering::SeqCst) => {
            Some(Reply::json(crate::app::testkit::lena()))
        }
        _ => None,
    })
}

fn save_new_password(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) {
    wait_for_label(harness, "Neues Passwort");
    assert!(painted(
        harness,
        "Eine Anmeldung über einen Anbieter wie Google bleibt nur, wenn sie zu"
    ));
    type_into(harness, "Neues Passwort", "parity-pass-123");
    click_role(harness, Role::Button, "Passwort speichern");
    wait_for_text(harness, "Passwort geändert. Andere Geräte sind abgemeldet.");
}

/// A reset that removed a provider's sign-in says so and leads to
/// Einstellungen › Sicherheit; one that removed none says nothing of it.
#[test]
fn a_reset_that_removed_a_provider_sign_in_says_so() {
    let _config = TempConfig::new("auth-reset-providers");
    let api = reset_api(1);
    let mut harness = launcher(&api, &format!("/reset-password{LINK}"));
    save_new_password(&mut harness);
    wait_for_text(
        &mut harness,
        "Die Anmeldung über einen Anbieter wurde entfernt. Du kannst sie unter Einstellungen › Sicherheit neu verbinden.",
    );
    click_role(&mut harness, Role::Button, "Sicherheit");
    wait_for(&mut harness, "Einstellungen › Sicherheit", |h| {
        h.query_by_label("Passwort geändert. Andere Geräte sind abgemeldet. Die Anmeldung über einen Anbieter wurde entfernt. Du kannst sie unter Einstellungen › Sicherheit neu verbinden.").is_none()
    });
    assert_eq!(href(&mut harness), "/settings/security");

    let api = reset_api(0);
    let mut harness = launcher(&api, &format!("/reset-password{LINK}"));
    save_new_password(&mut harness);
    assert!(
        harness
            .query_by_label_contains("Die Anmeldung über einen Anbieter wurde entfernt.")
            .is_none()
    );
}

/// The session answer of a server of `version`, nobody signed in.
fn signed_out_session(version: &str) -> Reply {
    Reply::json(serde_json::json!({
        "user": null, "csrf_token": "csrf", "operator": false, "server_version": version
    }))
}

/// The registration's card while the address waits for its confirmation:
/// each `POST /auth/login` body it sends, and whether the address is
/// confirmed by now.
fn inbox_api(
    confirmed: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> (
    FakeApi,
    std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>,
) {
    use std::sync::atomic::Ordering;
    let logins: std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>> = Default::default();
    let seen = logins.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("GET", "/auth/registration") => Some(Reply::json(serde_json::json!({"mode": "open"}))),
        ("POST", "/auth/register") => Some(mailed()),
        ("POST", "/auth/login") => {
            seen.lock().push(serde_json::from_str(body).expect("body"));
            Some(if confirmed.load(Ordering::SeqCst) {
                Reply::json(serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false
                }))
            } else {
                Reply::error(403, "email_unverified")
            })
        }
        ("GET", "/auth/session") if confirmed.load(Ordering::SeqCst) => Some(Reply::json(
            serde_json::json!({"user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false}),
        )),
        ("GET", "/auth/session") => Some(signed_out_session("0.17.0")),
        ("GET", "/me") if confirmed.load(Ordering::SeqCst) => {
            Some(Reply::json(crate::app::testkit::lena()))
        }
        _ => None,
    });
    (api, logins)
}

fn window_focus(harness: &mut egui_kittest::Harness<'_, crate::Launcher>, on: bool) {
    harness
        .input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .focused = Some(on);
    harness.run_steps(2);
}

/// "Postfach prüfen" asks again when the window comes back to the front,
/// at most every 10 s, without another mail; once the address is
/// confirmed that signs in.
#[test]
fn the_inbox_card_signs_in_once_the_window_is_back() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-inbox-focus");
    let confirmed = std::sync::Arc::new(AtomicBool::new(false));
    let (api, logins) = inbox_api(confirmed.clone());
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Ich habe bestätigt");
    harness.input_mut().time = Some(1_000.0);
    harness.run_steps(2);
    assert!(
        logins.lock().is_empty(),
        "no check before the window leaves"
    );

    window_focus(&mut harness, false);
    window_focus(&mut harness, true);
    wait_for(&mut harness, "the check", |_| logins.lock().len() == 1);
    assert_eq!(
        logins.lock()[0],
        serde_json::json!({
            "email": "mira@example.test",
            "password": "parity-pass-123",
            "resend_confirmation": false
        })
    );
    crate::app::testkit::wait_until_idle(&mut harness);
    // Still unconfirmed: the card says nothing.
    assert!(harness.query_by_label("Neuer Link gesendet.").is_none());
    assert!(
        harness
            .query_by_label("Noch nicht bestätigt. Öffne den Link aus der Mail.")
            .is_none()
    );

    // Back again within 10 s: no check.
    harness.input_mut().time = Some(1_009.0);
    window_focus(&mut harness, false);
    window_focus(&mut harness, true);
    crate::app::testkit::wait_until_idle(&mut harness);
    assert_eq!(logins.lock().len(), 1);

    confirmed.store(true, Ordering::SeqCst);
    harness.input_mut().time = Some(1_010.0);
    window_focus(&mut harness, false);
    window_focus(&mut harness, true);
    wait_for(&mut harness, "signed in", |h| {
        h.query_by_label("Ich habe bestätigt").is_none()
    });
    assert_eq!(logins.lock().len(), 2);
    assert_eq!(logins.lock()[1]["resend_confirmation"], false);
    assert_eq!(href(&mut harness), "/");
}

/// "Ich habe bestätigt" asks without a mail and says when the address is
/// not confirmed yet; "Link erneut senden" still mails a new link.
#[test]
fn the_inbox_card_says_when_the_address_is_not_confirmed_yet() {
    let _config = TempConfig::new("auth-inbox-button");
    let confirmed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (api, logins) = inbox_api(confirmed);
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Ich habe bestätigt");
    click_role(&mut harness, Role::Button, "Ich habe bestätigt");
    wait_for_text(
        &mut harness,
        "Noch nicht bestätigt. Öffne den Link aus der Mail.",
    );
    assert_eq!(logins.lock().len(), 1);
    assert_eq!(logins.lock()[0]["resend_confirmation"], false);
    assert!(harness.query_by_label("Neuer Link gesendet.").is_none());

    // The minute after the registration's mail is over.
    harness.input_mut().time = Some(100_000.0);
    wait_for_label(&mut harness, "Link erneut senden");
    click_role(&mut harness, Role::Button, "Link erneut senden");
    wait_for_text(&mut harness, "Neuer Link gesendet.");
    assert_eq!(logins.lock().len(), 2);
    assert_eq!(logins.lock()[1]["resend_confirmation"], true);
}

/// A second provider refusal while /login already shows the first one:
/// the navigation changes nothing, so the page itself fills the provider's
/// address in again and offers the link, after a wrong password too.
#[test]
fn a_second_provider_refusal_on_login_fills_the_address_again() {
    let _config = TempConfig::new("auth-oidc-unverified-again");
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => Some(back_to_the_app(body, &"a".repeat(64))),
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::status(
            409,
            serde_json::json!({
                "error": "oidc_account_unverified",
                "message": "x",
                "email": "neu@example.test"
            }),
        )),
        ("POST", "/auth/login") => Some(Reply::error(401, "invalid_credentials")),
        _ => google(method, at),
    });
    let mut harness = launcher(
        &api,
        "/login?oidc_error=account_unverified&email=neu%40example.test",
    );
    browser(&harness, true);
    let help = "Wir schicken dir einen Bestätigungslink an die Adresse oben.";
    wait_for_text(&mut harness, help);
    type_into(&mut harness, "E-Mail-Adresse", "x");
    type_into(&mut harness, "Passwort", "falsches-passwort");
    click_role(&mut harness, Role::Button, "Anmelden");
    wait_for_text(&mut harness, "E-Mail oder Passwort ist falsch.");
    assert!(!painted(&harness, help));

    click(&mut harness, "Über Google anmelden");
    wait_for_text(&mut harness, help);
    assert_eq!(
        input(&harness, "E-Mail-Adresse")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("neu@example.test")
    );
}

/// "Link erneut senden" while the window's own check is on its way: the
/// check mails nothing, so the resend goes out in its place.
#[test]
fn a_resend_during_the_windows_check_still_mails() {
    use std::sync::Arc;
    let _config = TempConfig::new("auth-inbox-resend-during-check");
    let gate = Arc::new((parking_lot::Mutex::new(false), parking_lot::Condvar::new()));
    let held = gate.clone();
    let logins: Arc<parking_lot::Mutex<Vec<serde_json::Value>>> = Default::default();
    let seen = logins.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("GET", "/auth/registration") => Some(Reply::json(serde_json::json!({"mode": "open"}))),
        ("POST", "/auth/register") => Some(mailed()),
        ("POST", "/auth/login") => {
            let body: serde_json::Value = serde_json::from_str(body).expect("body");
            let check = body["resend_confirmation"] == false;
            seen.lock().push(body);
            if check {
                // The check stays on its way until the test lets it go.
                let (open, opened) = &*held;
                let mut open = open.lock();
                while !*open {
                    opened.wait(&mut open);
                }
            }
            Some(Reply::error(403, "email_unverified"))
        }
        ("GET", "/auth/session") => Some(signed_out_session("0.17.0")),
        _ => None,
    });
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Ich habe bestätigt");
    // The minute after the registration's mail is over.
    harness.input_mut().time = Some(100_000.0);
    wait_for_label(&mut harness, "Link erneut senden");
    window_focus(&mut harness, false);
    window_focus(&mut harness, true);
    wait_for(&mut harness, "the check", |_| logins.lock().len() == 1);

    // Not `click_role`: that waits for the check, which the gate holds.
    click_role_now(&mut harness, Role::Button, "Link erneut senden");
    wait_for_text(&mut harness, "Neuer Link gesendet.");
    let (open, opened) = &*gate;
    *open.lock() = true;
    opened.notify_all();
    assert_eq!(logins.lock().len(), 2);
    assert_eq!(logins.lock()[1]["resend_confirmation"], true);
}

/// "Andere Adresse verwenden" starts over: the next address is checked as
/// soon as the window is back, whenever the old one was.
#[test]
fn another_address_is_checked_when_the_window_is_back() {
    let _config = TempConfig::new("auth-inbox-other-address");
    let confirmed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (api, logins) = inbox_api(confirmed);
    let mut harness = launcher(&api, "/register");
    fill_account(&mut harness);
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Ich habe bestätigt");
    harness.input_mut().time = Some(1_000.0);
    window_focus(&mut harness, false);
    window_focus(&mut harness, true);
    wait_for(&mut harness, "the first check", |_| {
        logins.lock().len() == 1
    });
    crate::app::testkit::wait_until_idle(&mut harness);

    click_role(&mut harness, Role::Button, "Andere Adresse verwenden");
    click_role(&mut harness, Role::Button, "Registrieren");
    wait_for_label(&mut harness, "Ich habe bestätigt");
    harness.input_mut().time = Some(1_005.0);
    window_focus(&mut harness, false);
    window_focus(&mut harness, true);
    wait_for(&mut harness, "the new address's check", |_| {
        logins.lock().len() == 2
    });
}

// ------------------------------------------- restoring a deactivated account

/// The requests `path` got, with their bodies.
type Sent = std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>;

/// After `signed_in` is set, the session and the account are Lena's.
pub(crate) fn lena_once(
    signed_in: &std::sync::atomic::AtomicBool,
    method: &str,
    at: &str,
) -> Option<Reply> {
    use std::sync::atomic::Ordering;
    match (method, at) {
        ("GET", "/auth/session") if signed_in.load(Ordering::SeqCst) => Some(Reply::json(
            serde_json::json!({"user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false}),
        )),
        ("GET", "/me") if signed_in.load(Ordering::SeqCst) => {
            Some(Reply::json(crate::app::testkit::lena()))
        }
        _ => None,
    }
}

/// Steps until the restore question is open, then answers it.
fn answer_restore(harness: &mut egui_kittest::Harness<'_, crate::Launcher>, button: &str) {
    wait_for_label(harness, "Dein Konto ist deaktiviert");
    click_role(harness, Role::Button, button);
}

/// GEL-287: a deactivated account's password sign-in asks first and leaves
/// the form as it was. "Abbrechen" sends nothing; "Konto wiederherstellen"
/// sends the same sign-in with `restore` and signs in.
#[test]
fn a_deactivated_account_is_asked_before_it_is_restored() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-restore-password");
    let sent = Sent::default();
    let seen = sent.clone();
    let signed_in = std::sync::Arc::new(AtomicBool::new(false));
    let flag = signed_in.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/login") => {
            let body: serde_json::Value = serde_json::from_str(body).expect("body");
            let restore = body["restore"] == true;
            seen.lock().push(body);
            Some(if restore {
                flag.store(true, Ordering::SeqCst);
                Reply::json(serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false
                }))
            } else {
                Reply::error(403, "account_deactivated")
            })
        }
        _ => lena_once(&flag, method, at),
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Anmelden");
    answer_restore(&mut harness, "Abbrechen");
    wait_for(&mut harness, "the question closed", |h| {
        h.query_by_label("Dein Konto ist deaktiviert").is_none()
    });
    harness.run_steps(5);
    assert_eq!(sent.lock().len(), 1, "Abbrechen sends nothing");
    assert!(!painted(&harness, "Dieses Konto ist deaktiviert."));
    assert_eq!(value(&harness, "E-Mail-Adresse"), "lena@example.test");

    click_role(&mut harness, Role::Button, "Anmelden");
    answer_restore(&mut harness, "Konto wiederherstellen");
    wait_for(&mut harness, "signed in", |h| {
        h.query_by_label("E-Mail-Adresse").is_none() && signed_in.load(Ordering::SeqCst)
    });
    let sent = sent.lock();
    assert_eq!(sent.len(), 3, "{sent:?}");
    for asked in &sent[..2] {
        assert!(asked.get("restore").is_none(), "{asked}");
    }
    assert_eq!(sent[2]["restore"], true);
    assert_eq!(sent[2]["email"], "lena@example.test");
    assert_eq!(sent[2]["password"], "parity-pass-123");
}

/// GEL-287: the provider's exchange refuses a deactivated account; the
/// page asks, "Abbrechen" starts nothing, and "Konto wiederherstellen"
/// starts the same provider's flow again with `restore`, which signs in.
#[test]
fn a_deactivated_account_restores_through_its_provider() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-restore-provider");
    let starts = Sent::default();
    let seen = starts.clone();
    let signed_in = std::sync::Arc::new(AtomicBool::new(false));
    let flag = signed_in.clone();
    let restoring = std::sync::Arc::new(AtomicBool::new(false));
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => {
            let start: serde_json::Value = serde_json::from_str(body).expect("body");
            restoring.store(start["restore"] == true, Ordering::SeqCst);
            seen.lock().push(start);
            Some(back_to_the_app(body, &"c".repeat(64)))
        }
        ("POST", "/auth/oidc/desktop/exchange") if restoring.load(Ordering::SeqCst) => {
            flag.store(true, Ordering::SeqCst);
            Some(Reply::json(serde_json::json!({
                "result": "signed_in", "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false
            })))
        }
        ("POST", "/auth/oidc/desktop/exchange") => Some(Reply::error(403, "account_deactivated")),
        _ => lena_once(&flag, method, at).or_else(|| google(method, at)),
    });
    let mut harness = launcher(&api, "/login?redirect=%2Fsettings%2Fprofile");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    answer_restore(&mut harness, "Abbrechen");
    wait_for(&mut harness, "the question closed", |h| {
        h.query_by_label("Dein Konto ist deaktiviert").is_none()
    });
    harness.run_steps(5);
    assert_eq!(starts.lock().len(), 1, "Abbrechen starts nothing");
    assert!(!painted(&harness, "Dieses Konto ist deaktiviert."));

    click(&mut harness, "Über Google anmelden");
    answer_restore(&mut harness, "Konto wiederherstellen");
    wait_for(&mut harness, "signed in", |h| {
        h.query_by_label("E-Mail-Adresse").is_none() && signed_in.load(Ordering::SeqCst)
    });
    let starts = starts.lock();
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert!(starts[1].get("restore").is_none());
    assert_eq!(starts[2]["restore"], true);
    assert_eq!(starts[2]["purpose"], "sign_in");
    assert_eq!(starts[2]["redirect"], "/settings/profile");
}

/// GEL-287: a password reset for a deactivated account leaves the link
/// unused and asks; "Konto wiederherstellen" sends the same token and
/// password again with `restore`.
#[test]
fn a_reset_link_restores_a_deactivated_account() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-restore-reset");
    let sent = Sent::default();
    let seen = sent.clone();
    let signed_in = std::sync::Arc::new(AtomicBool::new(false));
    let flag = signed_in.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/password-reset/confirm") => {
            let body: serde_json::Value = serde_json::from_str(body).expect("body");
            let restore = body["restore"] == true;
            seen.lock().push(body);
            Some(if restore {
                flag.store(true, Ordering::SeqCst);
                Reply::json(serde_json::json!({"csrf_token": "c2", "providers_removed": 0}))
            } else {
                Reply::error(403, "account_deactivated")
            })
        }
        _ => lena_once(&flag, method, at),
    });
    let token = "a".repeat(64);
    let mut harness = launcher(&api, &format!("/reset-password#token={token}"));
    wait_for_label(&mut harness, "Neues Passwort");
    type_into(&mut harness, "Neues Passwort", "ein-neues-passwort");
    harness.key_press(egui::Key::Enter);
    answer_restore(&mut harness, "Konto wiederherstellen");
    wait_for(&mut harness, "signed in", |_| {
        signed_in.load(Ordering::SeqCst)
    });
    let sent = sent.lock();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].get("restore").is_none());
    assert_eq!(sent[1]["restore"], true);
    for body in sent.iter() {
        assert_eq!(body["token"], token);
        assert_eq!(body["password"], "ein-neues-passwort");
    }
}

/// GEL-291: the refusal of an account waiting for its deletion names the
/// day (`until`); the question says so before it restores the account.
fn deletion_refusal() -> Reply {
    Reply::status(
        403,
        serde_json::json!({
            "error": "account_deactivated",
            "message": "This account is scheduled for deletion.",
            "until": "2036-12-01T10:00:00Z"
        }),
    )
}

/// "Am 1. Dezember 2036 wird es endgültig gelöscht. …"
fn deletion_lead() -> String {
    let due = chrono::DateTime::parse_from_rfc3339("2036-12-01T10:00:00Z")
        .unwrap()
        .to_utc();
    gelabber_i18n::auth::restore_deletion_lead(&crate::rules::format_day(due))
}

/// GEL-291: a password sign-in of an account whose deletion is scheduled
/// asks with the day it goes; "Konto wiederherstellen" sends the same
/// sign-in with `restore`, which signs in.
#[test]
fn an_account_waiting_for_its_deletion_names_the_day() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("auth-restore-deletion");
    let sent = Sent::default();
    let seen = sent.clone();
    let signed_in = std::sync::Arc::new(AtomicBool::new(false));
    let flag = signed_in.clone();
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/login") => {
            let body: serde_json::Value = serde_json::from_str(body).expect("body");
            let restore = body["restore"] == true;
            seen.lock().push(body);
            Some(if restore {
                flag.store(true, Ordering::SeqCst);
                Reply::json(serde_json::json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "c2", "operator": false
                }))
            } else {
                deletion_refusal()
            })
        }
        _ => lena_once(&flag, method, at),
    });
    let mut harness = launcher(&api, "/login");
    wait_for_label(&mut harness, "E-Mail-Adresse");
    type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
    type_into(&mut harness, "Passwort", "parity-pass-123");
    click_role(&mut harness, Role::Button, "Anmelden");
    wait_for_label(&mut harness, "Dein Konto wird gelöscht");
    assert!(painted(&harness, &deletion_lead()));
    assert!(
        harness
            .query_by_label("Dein Konto ist deaktiviert")
            .is_none()
    );
    click_role(&mut harness, Role::Button, "Konto wiederherstellen");
    wait_for(&mut harness, "signed in", |h| {
        h.query_by_label("E-Mail-Adresse").is_none() && signed_in.load(Ordering::SeqCst)
    });
    let sent = sent.lock();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1]["restore"], true);
}

/// GEL-291: the provider's exchange answers the same refusal as JSON, so
/// a provider sign-in names the day too.
#[test]
fn a_provider_sign_in_names_the_deletion_day() {
    let _config = TempConfig::new("auth-restore-deletion-provider");
    let api = FakeApi::start(false, move |method, at, body| match (method, at) {
        ("POST", "/auth/oidc/google/start") => Some(back_to_the_app(body, &"c".repeat(64))),
        ("POST", "/auth/oidc/desktop/exchange") => Some(deletion_refusal()),
        _ => google(method, at),
    });
    let mut harness = launcher(&api, "/login");
    browser(&harness, true);
    wait_for_label(&mut harness, "Über Google anmelden");
    click(&mut harness, "Über Google anmelden");
    wait_for_label(&mut harness, "Dein Konto wird gelöscht");
    assert!(painted(&harness, &deletion_lead()));
    harness.get_by_role_and_label(Role::Button, "Konto wiederherstellen");
}

/// GEL-291: after deleting the account here with a grace period the login
/// page names the day; an unreadable day reads as a deletion without one.
#[test]
fn the_login_page_names_the_deletion_day() {
    let api = FakeApi::start(false, |_, _, _| None);
    let due = chrono::DateTime::parse_from_rfc3339("2036-12-01T10:00:00Z")
        .unwrap()
        .to_utc();
    let day = crate::rules::format_day(due);
    for (until, said) in [
        (
            "2036-12-01T10%3A00%3A00%2B00%3A00",
            format!(
                "Dein Konto wird am {day} gelöscht. Melde dich bis dahin an, um es wiederherzustellen."
            ),
        ),
        ("morgen", "Dein Konto wurde gelöscht.".to_owned()),
    ] {
        let _config = TempConfig::new("auth-login-deletion-day");
        let mut harness = launcher(&api, &format!("/login?reason=deleted&until={until}"));
        wait_for_label(&mut harness, "E-Mail-Adresse");
        wait_for_label(&mut harness, &said);
    }
}
