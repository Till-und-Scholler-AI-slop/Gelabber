//! "Ton von" (GEL-230): the application whose sound the own Live sends, as
//! the settings and the Live menus offer it.

use egui::{Id, Sense, Ui, pos2, vec2};
use gelabber_call::{Call, CallState, Device, LiveApp};
use gelabber_i18n::{settings as names, voice as texts};

use crate::icons::{self, Icon};
use crate::screens::settings::controls;
use crate::screens::settings::prefs::Prefs;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

/// What there is to choose from: every application but Gelabber (""), those
/// playing now, and `current` (its id, and what to call it) where it is
/// quiet. With them the option that is `current`.
pub fn options(apps: &[Device], current: &str, name: &str) -> (Vec<(String, String)>, String) {
    // Apps before v0.6 saved the name as the id; the list shows the app.
    let playing = apps
        .iter()
        .find(|a| a.id == current)
        .or_else(|| apps.iter().find(|a| a.label == current));
    let chosen = playing.map_or(current, |a| &a.id).to_owned();
    let quiet = (playing.is_none() && !current.is_empty())
        .then(|| (chosen.clone(), names::media_live_sound_quiet(name)));
    let all = (String::new(), names::media_live_sound_all_apps().to_owned());
    let options = std::iter::once(all)
        .chain(quiet)
        .chain(apps.iter().map(|a| (a.id.clone(), a.label.clone())))
        .collect();
    (options, chosen)
}

/// Why the Live's sound comes from there. `running`: its source is picked;
/// `names_windows`: the system's picker lets Gelabber find out whose window
/// is shared (Windows).
fn note(app: &LiveApp, running: bool, names_windows: bool) -> Option<&'static str> {
    match app {
        LiveApp::Chosen(_) => None,
        LiveApp::Window(_) if running => Some(texts::live_sound_of_window()),
        LiveApp::Saved if running => Some(texts::live_sound_source_unnamed()),
        _ => names_windows.then(texts::live_sound_window_decides),
    }
}

/// "Ton von: {Anwendung}" in a Live menu `width` wide, its words `indent`
/// from the entry's padding; a press lists the applications. A choice goes to
/// the call at once and is saved.
pub fn entry(ui: &mut Ui, call: &Call, p: &mut Prefs, running: bool, width: f32, indent: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ctx = ui.ctx().clone();
    let (apps, app) = call.with_state(|s: &CallState| (s.devices.apps.clone(), s.live_app.clone()));
    let saved = &p.source_audio_app;
    let (options, chosen) = options(&apps, app.id(saved), app.name(saved));
    let name = if chosen.is_empty() {
        names::media_live_sound_all_apps()
    } else {
        apps.iter()
            .find(|a| a.id == chosen)
            .map_or(app.name(saved), |a| &a.label)
    };
    let label = texts::live_sound_from(name);
    let note = note(&app, running, cfg!(windows));

    let room = width - 10.0 - indent - 10.0 - 12.0 - 10.0;
    let title = Block::wrapped(ui, &label, text::UI, c.text, room);
    let small = note.map(|n| Block::wrapped(ui, n, text::META, c.muted, room));
    let words = title.height() + small.as_ref().map_or(0.0, |b| 2.0 + b.height());
    let size = vec2(width, (16.0 + words).max(36.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));
    let open_id = Id::unique("gelabber-live-sound-app-open");
    let was_open = ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let mut open = was_open != response.clicked();
    ctx.accesskit_node_builder(response.id, |node| {
        node.set_expanded(open);
        if let Some(note) = note {
            node.set_description(note);
        }
    });
    let keyed = response.has_focus() && crate::widgets::keyboard_focus(&ctx);
    if response.hovered() || keyed || open {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
    }
    if response.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let at = pos2(rect.left() + 10.0 + indent, rect.center().y - words / 2.0);
    title.paint(ui.painter(), at);
    if let Some(small) = small {
        small.paint(ui.painter(), at + vec2(0.0, title.height() + 2.0));
    }
    let chevron = pos2(rect.right() - 10.0 - 12.0, rect.center().y - 6.0);
    icons::paint(ui.painter(), Icon::Chevron, chevron, 12.0, c.muted);

    if open && !was_open {
        call.refresh_devices();
    }
    if open {
        match controls::select_list(&ctx, open_id, rect, &options, &chosen) {
            Some(None) => {}
            Some(Some(picked)) => {
                call.choose_live_app(&picked);
                p.source_audio_app = picked;
                open = false;
            }
            None => open = false,
        }
    }
    ctx.data_mut(|d| d.insert_temp(open_id, open));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, label: &str) -> Device {
        Device {
            id: id.into(),
            label: label.into(),
        }
    }

    #[test]
    fn a_quiet_application_stays_on_offer_under_its_name() {
        let apps = [device("firefox.exe", "Firefox")];
        let labels = |current: &str, name: &str| {
            let (options, chosen) = options(&apps, current, name);
            let labels: Vec<_> = options.into_iter().map(|(_, label)| label).collect();
            (labels, chosen)
        };
        let all = "Alle Anwendungen außer Gelabber";
        assert_eq!(
            labels("", ""),
            (vec![all.into(), "Firefox".into()], String::new())
        );
        assert_eq!(
            labels("game.exe", "Spiel"),
            (
                vec![all.into(), "Spiel (gerade still)".into(), "Firefox".into()],
                "game.exe".into()
            )
        );
        // As apps before v0.6 saved it.
        assert_eq!(
            labels("Firefox", "Firefox"),
            (vec![all.into(), "Firefox".into()], "firefox.exe".into())
        );
    }

    /// The menu says when the saved choice applies because nobody names the
    /// shared window's application, and nothing about a choice made by hand.
    #[test]
    fn the_menu_says_why_the_sound_comes_from_there() {
        let window = LiveApp::Window(device("game.exe", "Spiel"));
        let unnamed = Some(texts::live_sound_source_unnamed());
        for windows in [false, true] {
            assert_eq!(note(&LiveApp::Saved, true, windows), unnamed);
            assert_eq!(
                note(&window, true, windows),
                Some(texts::live_sound_of_window())
            );
            for running in [false, true] {
                assert_eq!(
                    note(&LiveApp::Chosen(String::new()), running, windows),
                    None
                );
            }
        }
        // Ahead of a Live only Windows can promise anything.
        assert_eq!(note(&LiveApp::Saved, false, false), None);
        assert_eq!(
            note(&LiveApp::Saved, false, true),
            Some(texts::live_sound_window_decides())
        );
    }
}
