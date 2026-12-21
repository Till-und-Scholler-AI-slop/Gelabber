//! "Server-Tag" in Profil (pages/ServerTagSetting.tsx, GEL-98): which tag
//! of the account's servers shows after its name, saved at once. Shown once
//! one of them has a tag, or while the choice does not show.

use egui::Ui;
use gelabber_client::{SET_SERVER_TAG, ServerTagChoice};
use gelabber_i18n::settings as texts;
use uuid::Uuid;

use super::controls::{self, Scope};
use super::settled;
use crate::app::AppCtx;
use crate::text::{self, Block};
use crate::theme::Theme;

#[derive(Default)]
pub struct State {
    /// Read again on this visit: a server was perhaps left meanwhile.
    read: bool,
    /// What is being saved.
    saving: Option<Option<Uuid>>,
    /// The last save failed: its note shows under the group.
    failed: bool,
}

pub fn group(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if !s.read {
        s.read = true;
        app.client.load_server_tags();
    }
    if s.saving.is_some()
        && let Some(result) = settled(app, SET_SERVER_TAG)
    {
        s.saving = None;
        s.failed = result.is_err();
    }
    let Some(choices) = app.client.with_state(|st| st.server_tags.clone()) else {
        return;
    };
    if choices.tags.is_empty() && choices.server_id.is_none() {
        return;
    }
    let chosen = s.saving.unwrap_or(choices.server_id);
    let hidden = chosen.filter(|server| choices.tags.iter().all(|c| c.tag.server_id != *server));
    let key = |server: Uuid| server.to_string();
    let none = (String::new(), texts::card_tag_none().to_owned());
    let options: Vec<(String, String)> = std::iter::once(none)
        .chain(hidden.map(|server| (key(server), texts::card_tag_hidden().to_owned())))
        .chain(
            choices
                .tags
                .iter()
                .map(|choice| (key(choice.tag.server_id), label(choice))),
        )
        .collect();

    let c = Theme::of(ui.ctx()).c;
    ui.add_space(32.0);
    controls::group_legend(ui, texts::card_tag_title(), Some(Scope::Account));
    ui.add_space(12.0);
    let name = texts::card_tag_label();
    controls::paint(ui, ui.cursor().min, name, text::UI, c.text);
    ui.add_space(text::UI.line_px() + 4.0);
    controls::hint(ui, texts::card_tag_hint());
    ui.add_space(10.0);
    let widest = options
        .iter()
        .map(|(_, shown)| Block::single(ui, shown, text::BODY, c.text).width())
        .fold(0.0, f32::max);
    let mut value = chosen.map(key).unwrap_or_default();
    let changed = controls::column(ui, widest + 12.0 + 34.0, |ui| {
        controls::select_named(ui, "server-tag", Some(name), &options, &mut value)
    });
    if changed && s.saving.is_none() {
        let server = Uuid::parse_str(&value).ok();
        if server != choices.server_id {
            s.saving = Some(server);
            s.failed = false;
            app.client.set_server_tag(server);
        }
    }
    if hidden.is_some() {
        ui.add_space(10.0);
        controls::hint(ui, texts::card_tag_hidden_hint());
    }
    if s.failed {
        ui.add_space(6.0);
        let w = ui.available_width();
        controls::read_paragraph(
            ui,
            "gelabber-server-tag-failed",
            egui::Role::Alert,
            texts::card_tag_failed(),
            text::META,
            c.danger,
            w,
        );
    }
}

/// "🎬 FILM · Filmclub".
fn label(choice: &ServerTagChoice) -> String {
    let tag = &choice.tag;
    let emoji = tag.emoji.as_ref().map(|emoji| format!("{emoji} "));
    let server = &choice.name;
    format!("{}{} · {server}", emoji.unwrap_or_default(), tag.text) // i18n-ok
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, LENA, Reply, click_role, launcher, wait_for, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    type Harness = egui_kittest::Harness<'static, crate::Launcher>;

    const FILMCLUB: &str = "00000000-0000-4000-8000-0000000000d1";
    const LABEL: &str = "Tag hinter deinem Namen";
    const FILM: &str = "🎬 FILM · Filmclub";

    /// What the select shows, once it is drawn.
    fn chosen(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Option<String> {
        h.query_all_by_role_and_label(Role::ComboBox, LABEL)
            .next()?
            .accesskit_node()
            .value()
    }

    fn choices(server: Option<&str>, shown: bool) -> Value {
        let film = json!({"server_id": FILMCLUB, "name": "Filmclub", "icon_url": null,
            "text": "FILM", "emoji": "🎬"});
        json!({"server_id": server, "tags": if shown { json!([film]) } else { json!([]) }})
    }

    /// Profil with `kept` as the server's `/me/server-tag` (null: 404, as
    /// from a v0.28 server); its writes, the first refused, go to `puts`.
    fn profile(kept: Value, puts: Arc<Mutex<Vec<String>>>) -> (FakeApi, Harness) {
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/me/server-tag") if !kept.is_null() => Some(Reply::json(kept.clone())),
            ("PUT", "/me/server-tag") => {
                let mut puts = puts.lock();
                puts.push(body.to_owned());
                Some(match puts.len() {
                    1 => Reply::error(500, "internal"),
                    _ => Reply::json(choices(Some(FILMCLUB), true)),
                })
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/profile");
        // The whole page: a row out of view takes no click.
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for(&mut harness, "the choice read", |_| {
            api.saw("GET /me/server-tag")
        });
        wait_until_idle(&mut harness);
        (api, harness)
    }

    /// GEL-98: nobody wears a tag at first; a chosen one is saved at once,
    /// and a failed save says so and leaves the earlier choice.
    #[test]
    fn a_tag_is_chosen_and_saved_at_once() {
        let _config = TempConfig::new("settings-server-tag");
        let puts: Arc<Mutex<Vec<String>>> = Arc::default();
        let (_api, mut harness) = profile(choices(None, true), puts.clone());
        assert_eq!(chosen(&harness).as_deref(), Some("Kein Tag"));
        let choose = |h: &mut Harness| {
            click_role(h, Role::ComboBox, LABEL);
            click_role(h, Role::ListBoxOption, FILM);
        };
        choose(&mut harness);
        wait_for(&mut harness, "the note", |h| {
            h.query_by_role_and_label(Role::Alert, "Die Auswahl konnte nicht gespeichert werden.")
                .is_some()
        });
        wait_until_idle(&mut harness);
        assert_eq!(chosen(&harness).as_deref(), Some("Kein Tag"));
        choose(&mut harness);
        wait_for(&mut harness, "the save", |h| {
            puts.lock().len() == 2 && chosen(h).as_deref() == Some(FILM)
        });
        wait_until_idle(&mut harness);
        assert_eq!(chosen(&harness).as_deref(), Some(FILM));
        assert!(harness.query_all_by_role(Role::Alert).next().is_none());
        let body = json!({"server_id": FILMCLUB}).to_string();
        assert_eq!(*puts.lock(), [body.clone(), body]);
    }

    /// A chosen tag that does not show keeps the choice, with the reason;
    /// without any tag, and on a v0.28 server (remove in v0.30), there is
    /// nothing to choose.
    #[test]
    fn the_choice_shows_only_where_there_is_one() {
        for (kept, shown) in [
            (
                choices(Some(FILMCLUB), false),
                Some("Zurzeit nicht sichtbar"),
            ),
            (choices(None, false), None),
            (Value::Null, None),
        ] {
            let _config = TempConfig::new("settings-server-tag-shown");
            let (_api, harness) = profile(kept, Arc::default());
            assert_eq!(chosen(&harness).as_deref(), shown);
        }
    }
    /// Chosen on another device, the account's own profile frame reads the
    /// choice again.
    #[test]
    fn a_choice_made_elsewhere_is_read_again() {
        let _config = TempConfig::new("settings-server-tag-pf");
        let kept = Arc::new(Mutex::new(choices(None, true)));
        let served = kept.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", "/me/server-tag") => Some(Reply::json(served.lock().clone())),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the choice", |h| {
            chosen(h).as_deref() == Some("Kein Tag")
        });
        wait_until_idle(&mut harness);
        *kept.lock() = choices(Some(FILMCLUB), true);
        api.gateway.push(json!({"op": "pf", "u": null, "p": {
            "user_id": LENA, "name": "Lena", "username": "lena", "avatar_url": null,
            "status_text": null, "accent_color": null, "avatar_decoration": null
        }}));
        wait_for(&mut harness, "the choice read again", |h| {
            chosen(h).as_deref() == Some(FILM)
        });
    }
}
