//! "Nachrichten" in "Darstellung" (GEL-244; `MessageSettings` in
//! pages/AppearanceSettings.tsx): what messages show, kept in the account
//! for every device.

use egui::{Context, Id, Ui};
use gelabber_client::{Client, DisplayChange, DisplaySettings};
use gelabber_i18n::{common, settings as texts};

use super::controls::{self, Scope, Status};
use super::section::Section;
use super::settled;
use crate::app::AppCtx;

#[derive(Default)]
pub struct State {
    saving: bool,
    status: Status,
}

fn shown_id() -> Id {
    Id::unique("gelabber-display-settings")
}

/// Hands the account's choices to what draws messages; the app calls it
/// every frame.
pub(super) fn follow(ctx: &Context, client: &Client) {
    let shown = client.with_state(|s| s.display_settings);
    show(ctx, shown.unwrap_or_default());
}

pub(crate) fn show(ctx: &Context, settings: DisplaySettings) {
    ctx.data_mut(|d| d.insert_temp(shown_id(), settings));
}

/// How the account wants messages shown.
pub fn shown(ctx: &Context) -> DisplaySettings {
    ctx.data(|d| d.get_temp(shown_id())).unwrap_or_default()
}

/// The switches; a choice shows at once. A v0.31 server keeps none of it
/// (remove in v0.33).
pub(super) fn group(ui: &mut Ui, app: &AppCtx, s: &mut State) {
    let Some(known) = app.client.with_state(|st| st.display_settings) else {
        return;
    };
    if s.saving
        && let Some(result) = settled(app, "set_display_settings")
    {
        s.saving = false;
        match result {
            Ok(()) => s.status.success(ui, common::saved()),
            Err(_) => s.status.error(ui, common::not_saved()),
        }
    }
    ui.add_space(32.0);
    controls::section_legend(
        ui,
        Section::MessageContent,
        texts::appearance_messages(),
        Scope::Account,
    );
    let mut change = DisplayChange::default();
    for (id, label, hint, on, changed) in [
        (
            "autoplay-gifs",
            texts::appearance_autoplay_gifs(),
            texts::appearance_autoplay_gifs_hint(),
            known.autoplay_gifs,
            &mut change.autoplay_gifs,
        ),
        (
            "link-previews",
            texts::appearance_link_previews(),
            texts::appearance_link_previews_hint(),
            known.link_previews,
            &mut change.link_previews,
        ),
        (
            "show-reactions",
            texts::appearance_show_reactions(),
            texts::appearance_show_reactions_hint(),
            known.reactions,
            &mut change.reactions,
        ),
    ] {
        let mut on = on;
        if controls::switch_row(ui, id, label, Some(hint), &mut on, false) {
            *changed = Some(on);
        }
    }
    if change != DisplayChange::default() {
        s.saving = true;
        app.client.set_display_settings(change);
    }
    let width = ui.available_width();
    s.status.ui(ui, width);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click_last, launcher, wait_for, wait_for_label, wait_for_text, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

    const GIFS: &str = "GIFs automatisch abspielen";
    const REACTIONS: &str = "Reaktionen anzeigen";

    /// Lena's "Darstellung" on a server whose `/me/display-settings`
    /// answers with `settings`.
    fn appearance(
        settings: impl Fn(&str, &str) -> Reply + Send + Sync + 'static,
    ) -> (FakeApi, Harness<'static>) {
        let api = FakeApi::start(true, move |method, path, body| match path {
            "/me/display-settings" => Some(settings(method, body)),
            _ => workspace(method, path),
        });
        let harness = launcher(&api, "/settings/appearance#messages");
        (api, harness)
    }

    /// The row and its knob are both the switch.
    fn on(harness: &Harness<'_>, label: &str) -> Option<bool> {
        let mut switches = harness.query_all_by_role_and_label(Role::Switch, label);
        let row = switches.next()?;
        Some(row.accesskit_node().toggled() == Some(Toggled::True))
    }

    #[test]
    fn the_switches_are_the_accounts_and_a_change_is_saved() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("display-settings");
        let stored = json!({"autoplay_gifs": false, "link_previews": true, "reactions": true});
        let kept = Arc::new(Mutex::new((stored, Vec::<Value>::new())));
        let server = kept.clone();
        let (_api, mut harness) = appearance(move |method, body| {
            let (stored, sent) = &mut *server.lock();
            if method == "PUT" {
                let change: Value = serde_json::from_str(body).unwrap();
                for (key, value) in change.as_object().unwrap() {
                    stored[key] = value.clone();
                }
                sent.push(change);
            }
            Reply::json(stored.clone())
        });
        wait_for(&mut harness, "the account's switches", |h| {
            on(h, GIFS) == Some(false) && on(h, REACTIONS) == Some(true)
        });
        click_last(&mut harness, Role::Switch, REACTIONS);
        wait_for_label(&mut harness, "Gespeichert.");
        assert_eq!(on(&harness, REACTIONS), Some(false));
        assert_eq!(kept.lock().1, [json!({"reactions": false})]);
    }

    /// Remove in v0.33.
    #[test]
    fn a_v0_31_server_offers_none() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("display-settings-old");
        let (_api, mut harness) = appearance(|_, _| Reply::error(404, "not_found"));
        wait_for_text(&mut harness, "App-Symbol");
        crate::app::testkit::wait_until_idle(&mut harness);
        assert_eq!(on(&harness, GIFS), None);
    }
}
