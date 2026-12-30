//! "Ton von" (GEL-230): the application whose sound the own Live sends, as
//! the settings offer it.

use gelabber_call::Device;
use gelabber_i18n::settings as names;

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
}
