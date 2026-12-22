//! A new server (GEL-115): what "Server erstellen" keeps and sends, the
//! first channels in the reader's language, and "Erste Schritte".

use std::sync::Arc;

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use super::state::{self, AddStep, Dialog};
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, english_account, film_night, launcher,
    raw_body, v029_session, wait_for, wait_for_label, wait_for_path, wait_for_text,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::controls::{ImageFile, ImageFlow};
use crate::widgets::crop::CropTarget;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
/// Writes with their bodies.
type Writes = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

const NEW: &str = "00000000-0000-4000-8000-0000000000a9";

/// `workspace`'s Wohnzimmer as `id`, created just now with the channels a
/// new server starts with, as the API sends it to a German creator.
fn new_server(id: &str) -> Value {
    let created = chrono::Utc::now();
    let mut detail = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
    for (list, keys) in [
        ("categories", ["text_channels", "voice_channels"]),
        ("channels", ["general", "living_room"]),
    ] {
        let rows = detail[list].as_array_mut().unwrap();
        rows.truncate(2);
        for (row, key) in rows.iter_mut().zip(keys) {
            row["starter_key"] = json!(key);
            row["server_id"] = json!(id);
            // The API makes them a moment after their server.
            row["created_at"] = json!(created + chrono::TimeDelta::milliseconds(3));
        }
    }
    detail["id"] = json!(id);
    detail["created_at"] = json!(created);
    detail
}

/// The app at Wohnzimmer with a name in "Server erstellen" and the crop
/// dialog open over it. `icon` answers the picture's upload.
fn cropping(
    config: &TempConfig,
    icon: impl Fn() -> Reply + Send + Sync + 'static,
) -> (Harness, FakeApi, Writes) {
    let writes: Writes = Arc::default();
    let log = writes.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if method != "GET" {
            log.lock().push((format!("{method} {path}"), raw_body()));
        }
        match (method, path) {
            ("POST", "/servers") => Some(Reply::status(201, new_server(NEW))),
            ("GET", p) if p == format!("/servers/{NEW}") => Some(Reply::json(new_server(NEW))),
            ("PUT", p) if p == format!("/servers/{NEW}/icon") => Some(icon()),
            _ => workspace(method, path),
        }
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Choose);
    click_role(&mut h, Role::Button, "Server erstellen");
    wait_until_idle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text("Werkstatt");
    h.run_steps(2);

    let file = config.dir.join("wide.png");
    image::RgbaImage::from_pixel(400, 300, image::Rgba([40, 160, 40, 255]))
        .save(&file)
        .expect("png");
    let ctx = h.ctx.clone();
    state::with(&ctx, |s| {
        let Some(Dialog::Add { picture, .. }) = &mut s.dialog else {
            panic!("the dialog");
        };
        let target = CropTarget::SERVER_IMAGE;
        picture.flow = Some(ImageFlow::open(&ctx, ImageFile::Path(file), target));
    });
    wait_for_label(&mut h, "Bild zuschneiden");
    (h, api, writes)
}

/// [`cropping`] with the crop applied.
fn filled(
    config: &TempConfig,
    icon: impl Fn() -> Reply + Send + Sync + 'static,
) -> (Harness, FakeApi, Writes) {
    let (mut h, api, writes) = cropping(config, icon);
    click(&mut h, "Anwenden");
    // "Entfernen" is there as long as a picture is.
    wait_for_label(&mut h, "Entfernen");
    (h, api, writes)
}

/// The starter layouts say what they hold, "Leer" is chosen first, and the
/// server is made from the chosen one.
#[test]
fn a_starter_layout_can_be_chosen() {
    let _config = TempConfig::new("new-server-layout");
    let writes = Writes::default();
    let log = writes.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "POST" {
            log.lock().push((format!("{method} {path}"), raw_body()));
        }
        match (method, path) {
            ("GET", "/templates") => Some(Reply::json(json!([
                {"id": "empty", "name": "Leer", "layout": {
                    "roles": [], "categories": [], "channels": [
                        {"name": "general", "starter_key": "general", "kind": "text",
                         "category": null, "seen_by": null}]}},
                {"id": "friends", "name": "Freunde", "layout": film_night()},
            ]))),
            ("POST", "/servers") => Some(Reply::status(201, new_server(NEW))),
            ("GET", p) if p == format!("/servers/{NEW}") => Some(Reply::json(new_server(NEW))),
            _ => workspace(method, path),
        }
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Create);
    wait_for_label(&mut h, "Freunde");
    let card = |h: &Harness, name: &str| {
        let card = h.get_by_role_and_label(Role::RadioButton, name);
        let node = card.accesskit_node();
        (node.toggled() == Some(Toggled::True), node.description())
    };
    assert_eq!(card(&h, "Leer"), (true, Some("#allgemein".into())));
    let friends = "#allgemein, regie\nRollen: Moderation, Filmfans";
    assert_eq!(card(&h, "Freunde"), (false, Some(friends.into())));

    click_role(&mut h, Role::RadioButton, "Freunde");
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text("Werkstatt");
    h.run_steps(2);
    click_role(&mut h, Role::Button, "Erstellen");
    wait_for_path(&mut h, &format!("/s/{NEW}"));
    let writes = writes.lock();
    let (_, body) = writes.iter().find(|(l, _)| l == "POST /servers").unwrap();
    let body: Value = serde_json::from_slice(body).unwrap();
    assert_eq!(body, json!({"name": "Werkstatt", "template": "friends"}));
}

/// It would make an ordinary server whatever was chosen (remove in v0.31).
#[test]
fn a_v029_server_offers_no_layouts() {
    let _config = TempConfig::new("new-server-v029");
    let api = FakeApi::start(true, |method, path, _| {
        v029_session(method, path).or_else(|| workspace(method, path))
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Create);
    wait_until_idle(&mut h);
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    assert_eq!(
        name.accesskit_node().description().as_deref(),
        Some("Mit #allgemein und einem Sprachkanal.")
    );
    assert!(!api.saw("GET /templates"));
}

/// Esc in the crop dialog closes that one alone; the next one is the
/// dialog's under it, which asks about the typed name.
#[test]
fn esc_in_the_crop_dialog_keeps_the_new_server() {
    const QUESTION: &str = "Änderungen verwerfen?";
    let config = TempConfig::new("new-server-crop-esc");
    let (mut h, _api, writes) = cropping(&config, || Reply::error(403, "forbidden"));
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label(QUESTION).is_none());
    assert!(h.query_by_label("Bild zuschneiden").is_none());
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    assert_eq!(name.accesskit_node().value().as_deref(), Some("Werkstatt"));

    h.key_press(Key::Escape);
    wait_for_label(&mut h, QUESTION);
    click_role(&mut h, Role::Button, "Verwerfen");
    wait_until_idle(&mut h);
    assert!(state::with(&h.ctx, |s| s.dialog.is_none()));
    assert!(writes.lock().is_empty());
}

/// "Zurück" to the choices and forward again keeps the name and the
/// picture; the picture goes up once the server exists.
#[test]
fn creating_a_server_keeps_the_input_and_uploads_the_picture() {
    let config = TempConfig::new("new-server-picture");
    let (mut h, _api, writes) = filled(&config, || {
        let mut server = new_server(NEW);
        server["icon_url"] = json!("/api/server-icons/neu");
        Reply::json(server)
    });
    click_role(&mut h, Role::Button, "Zurück");
    wait_until_idle(&mut h);
    assert!(h.query_by_label("Entfernen").is_none());
    click_role(&mut h, Role::Button, "Server erstellen");
    wait_for_label(&mut h, "Entfernen");
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    assert_eq!(name.accesskit_node().value().as_deref(), Some("Werkstatt"));
    assert!(writes.lock().is_empty());

    click_role(&mut h, Role::Button, "Erstellen");
    wait_for_path(&mut h, &format!("/s/{NEW}"));
    let client = h.state_mut().app().expect("the app").client().clone();
    wait_for(&mut h, "the picture", |_| {
        client.with_state(|s| {
            let server = s.server(NEW.parse().unwrap());
            server.is_some_and(|server| server.icon_url.is_some())
        })
    });
    let writes = writes.lock();
    let of = |line: &str| writes.iter().position(|(l, _)| l == line).expect("sent");
    let created = of("POST /servers");
    let uploaded = of(&format!("PUT /servers/{NEW}/icon"));
    assert!(created < uploaded);
    let body: Value = serde_json::from_slice(&writes[created].1).unwrap();
    assert_eq!(body, json!({"name": "Werkstatt"}));
    let sent = image::load_from_memory(&writes[uploaded].1).expect("an image");
    assert_eq!((sent.width(), sent.height()), (256, 256));
}

#[test]
fn a_server_whose_picture_failed_opens_and_says_so() {
    let config = TempConfig::new("new-server-picture-failed");
    let (mut h, _api, _) = filled(&config, || Reply::error(403, "forbidden"));
    click_role(&mut h, Role::Button, "Erstellen");
    wait_for_path(&mut h, &format!("/s/{NEW}"));
    wait_for_text(
        &mut h,
        "Server erstellt, aber das Bild wurde nicht gespeichert. Du kannst es in den Servereinstellungen festlegen.",
    );
}

/// The new server as Lena opens it, in the language `english` says.
fn opened(english: bool, writes: &Writes) -> (Harness, FakeApi) {
    let log = writes.clone();
    // One answer for the whole test: its times stay the same.
    let detail = new_server(HOME);
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "PATCH" {
            log.lock().push((format!("{method} {path}"), raw_body()));
            let channel = json!({"category_id": null, "limited": false, "role_ids": []});
            let mut row = detail["channels"][0].clone();
            row.as_object_mut()?.extend(channel.as_object()?.clone());
            return Some(Reply::json(row));
        }
        match (method, path) {
            ("GET", "/servers") => Some(Reply::json(json!([detail]))),
            ("GET", p) if p == format!("/servers/{HOME}") => Some(Reply::json(detail.clone())),
            _ if english => english_account(method, path).or_else(|| workspace(method, path)),
            _ => workspace(method, path),
        }
    });
    let h = launcher(&api, &format!("/s/{HOME}"));
    (h, api)
}

/// The first channels are named in the reader's language wherever they
/// show, and saving a new name makes one a channel like any other.
#[test]
fn the_first_channels_are_named_in_the_readers_language() {
    let _config = TempConfig::new("new-server-names");
    let writes = Writes::default();
    let (mut h, _api) = opened(true, &writes);
    for name in ["Text channels", "general", "Living room"] {
        wait_for(&mut h, name, |h| {
            h.query_all_by_label_contains(name).next().is_some()
        });
    }
    assert!(h.query_by_label("allgemein").is_none());

    let client = h.state_mut().app().expect("the app").client().clone();
    let home: Uuid = HOME.parse().unwrap();
    // The sidebar paints this heading without a label.
    let voice = client.with_state(|s| s.detail(home).unwrap().categories[1].name().to_owned());
    assert_eq!(voice, "Voice channels");
    let save = |h: &mut Harness, name: &str| {
        let channel = client
            .with_state(|s| s.channel(ALLGEMEIN.parse().unwrap()).cloned())
            .unwrap();
        super::dialogs::open_channel(&h.ctx.clone(), home, Some(&channel), None);
        wait_for_label(h, "Save");
        let field = h.get_by_role_and_label(Role::TextInput, "Name");
        assert_eq!(field.accesskit_node().value().as_deref(), Some("general"));
        field.focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, "Name")
            .type_text(name);
        h.run_steps(2);
        let before = writes.lock().len();
        click_role(h, Role::Button, "Save");
        wait_for(h, "the save", |_| writes.lock().len() > before);
        wait_until_idle(h);
        let sent: Value = serde_json::from_slice(&writes.lock().last().unwrap().1).unwrap();
        (sent["name"].clone(), sent["starter_key"].clone())
    };
    // Saved as it shows, it stays what it is.
    assert_eq!(save(&mut h, "general"), (Value::Null, Value::Null));
    // The name the server stored is still a new one to this reader.
    assert_eq!(save(&mut h, "allgemein"), (json!("allgemein"), json!("")));
}

/// Each step leads to where it is done and ticks itself; hidden, the list
/// stays away.
#[test]
fn the_first_steps_tick_themselves_and_can_be_hidden() {
    let _config = TempConfig::new("new-server-steps");
    let (mut h, _api) = opened(false, &Writes::default());
    wait_for_label(&mut h, "Erste Schritte");
    // Alone here, but the list says how to change that.
    assert!(
        h.query_by_label("Noch keine weiteren Mitglieder.")
            .is_none()
    );
    click_role(&mut h, Role::Button, "Kanal erstellen");
    wait_for(&mut h, "the channel dialog", |h| {
        h.query_by_role_and_label(Role::Heading, "Kanal erstellen")
            .is_some()
    });
    h.key_press(Key::Escape);
    wait_until_idle(&mut h);
    click_role(&mut h, Role::Button, "Einstellungen öffnen");
    wait_for_path(&mut h, &format!("/s/{HOME}/settings"));
    wait_until_idle(&mut h);
    h.state_mut()
        .app()
        .expect("the app")
        .navigate(&format!("/s/{HOME}"));
    wait_for_label(&mut h, "Einstellungen öffnen Erledigt");
    for open in ["Serverbild festlegen", "Kanal erstellen"] {
        assert!(
            h.query_by_role_and_label(Role::Button, open).is_some(),
            "{open}"
        );
    }

    click_role(&mut h, Role::Button, "Ausblenden");
    wait_until_idle(&mut h);
    assert!(h.query_by_label("Erste Schritte").is_none());
    assert!(
        h.query_by_label("Noch keine weiteren Mitglieder.")
            .is_none()
    );
}
