//! Linux: the desktop's light or dark preference, which Chromium reads for
//! `prefers-color-scheme` and winit does not report there, its accent
//! colour for "System", and whether it asks for less motion
//! (platform/motion.rs) or more contrast (platform/contrast.rs). The Settings portal's `org.freedesktop.appearance`
//! `color-scheme`, `accent-color` and `contrast` and the settings of [`MOTION`], read
//! once and then followed through `SettingChanged`.

use egui::Color32;
use zbus::blocking::{MessageIterator, connection};
use zbus::zvariant::{OwnedValue, Value};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";
const ACCENT: &str = "accent-color";
const CONTRAST: &str = "contrast";
/// Where desktops say that animations are off (GEL-252): the portal's own
/// setting (since 1.21; KDE's follows its animation speed), GNOME's
/// switch, and the animation speed itself from an older KDE portal, which
/// does not announce its changes.
const MOTION: [(&str, &str); 3] = [
    (NAMESPACE, "reduced-motion"),
    ("org.gnome.desktop.interface", "enable-animations"),
    ("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
];

/// One of the desktop's appearance settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// The light or dark preference: dark or not.
    Dark(bool),
    /// The accent colour, `None` where the desktop sets none.
    Accent(Option<Color32>),
    /// Whether animations are to stand still.
    ReducedMotion(bool),
    /// Whether it asks for more contrast.
    MoreContrast(bool),
}

/// Calls `change` with each setting on a thread of its own: at once, then
/// on every change. `bus` is an address for tests, else the session bus.
/// Without a portal it never calls.
pub fn watch(bus: Option<String>, change: impl Fn(Change) + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("gelabber-scheme".into())
        .spawn(move || {
            if let Err(e) = follow(bus.as_deref(), &change) {
                tracing::info!("color scheme: {e}");
            }
        });
    if let Err(e) = spawned {
        tracing::info!("color scheme: {e}");
    }
}

fn follow(bus: Option<&str>, change: &dyn Fn(Change)) -> zbus::Result<()> {
    let conn = match bus {
        Some(address) => connection::Builder::address(address)?.build()?,
        None => connection::Builder::session()?.build()?,
    };
    // Subscribed before the read, so no change falls between the two.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(SETTINGS)?
        .member("SettingChanged")?
        .path(PATH)?
        .build();
    let changes = MessageIterator::for_match_rule(rule, &conn, None)?;
    // ReadOne since version 2 of the portal, Read (a variant in a variant)
    // before.
    let read = |method: &str, namespace: &str, key: &str| {
        conn.call_method(
            Some(DESKTOP),
            PATH,
            Some(SETTINGS),
            method,
            &(namespace, key),
        )
        .and_then(|reply| reply.body().deserialize::<OwnedValue>())
    };
    let read = |namespace: &str, key: &str| {
        read("ReadOne", namespace, key).or_else(|_| read("Read", namespace, key))
    };
    // A portal without light or dark may still know the motion.
    let mut motion =
        MOTION.map(|(namespace, key)| read(namespace, key).ok().and_then(|v| still(&v)));
    if let Some(reduced) = asked(&motion) {
        change(Change::ReducedMotion(reduced));
    }
    match read(NAMESPACE, KEY) {
        Ok(value) => {
            if let Some(value) = number(&value) {
                change(Change::Dark(value == 1));
            }
        }
        Err(e) if asked(&motion).is_none() => return Err(e),
        Err(_) => {}
    }
    // Portals before version 2 (and desktops without one) have no accent.
    if let Ok(value) = read(NAMESPACE, ACCENT) {
        change(Change::Accent(accent(&value)));
    }
    if let Ok(value) = read(NAMESPACE, CONTRAST)
        && let Some(value) = number(&value)
    {
        change(Change::MoreContrast(value == 1));
    }
    for message in changes {
        let message = message?;
        let Ok((namespace, key, value)) =
            message.body().deserialize::<(String, String, OwnedValue)>()
        else {
            continue;
        };
        if let Some(i) = MOTION.iter().position(|m| *m == (&*namespace, &*key)) {
            motion[i] = still(&value);
            change(Change::ReducedMotion(asked(&motion).unwrap_or(false)));
            continue;
        }
        if namespace != NAMESPACE {
            continue;
        }
        if key == KEY
            && let Some(value) = number(&value)
        {
            change(Change::Dark(value == 1));
        } else if key == ACCENT {
            change(Change::Accent(accent(&value)));
        } else if key == CONTRAST
            && let Some(value) = number(&value)
        {
            change(Change::MoreContrast(value == 1));
        }
    }
    Ok(())
}

/// `(ddd)`, sRGB in 0..1; anything out of range means no accent (the
/// portal's documentation). Unwraps Read's extra variant.
fn accent(value: &Value<'_>) -> Option<Color32> {
    match value {
        Value::Value(inner) => accent(inner),
        Value::Structure(s) => {
            let channel = |v: &Value<'_>| match v {
                Value::F64(x) if (0.0..=1.0).contains(x) => Some((x * 255.0).round() as u8),
                _ => None,
            };
            match s.fields() {
                [r, g, b] => Some(Color32::from_rgb(channel(r)?, channel(g)?, channel(b)?)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether one of the [`MOTION`] settings asks for less motion, each in its
/// own type: 1 of `reduced-motion`, `enable-animations` off, an animation
/// speed of 0. Unwraps Read's extra variant.
fn still(value: &Value<'_>) -> Option<bool> {
    match value {
        Value::U32(preference) => Some(*preference == 1),
        Value::Bool(animations) => Some(!animations),
        Value::Str(factor) => factor.parse::<f64>().ok().map(|factor| factor == 0.0),
        Value::Value(inner) => still(inner),
        _ => None,
    }
}

/// One setting that asks for less motion is enough; `None` where the
/// desktop has none of them.
fn asked(motion: &[Option<bool>]) -> Option<bool> {
    motion.iter().copied().flatten().reduce(|a, b| a || b)
}

/// `color-scheme`: 0 no preference, 1 dark, 2 light; `contrast`: 1 more.
/// Unwraps Read's extra variant.
fn number(value: &Value<'_>) -> Option<u32> {
    match value {
        Value::U32(n) => Some(*n),
        Value::Value(inner) => number(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::platform::testing::private_bus;

    struct Portal;

    fn rgb(r: f64, g: f64, b: f64) -> Value<'static> {
        Value::Structure((r, g, b).into())
    }

    #[zbus::interface(name = "org.freedesktop.portal.Settings")]
    impl Portal {
        fn read_one(&self, namespace: String, key: String) -> zbus::fdo::Result<OwnedValue> {
            let value = match (namespace.as_str(), key.as_str()) {
                (NAMESPACE, KEY) => Value::from(1u32),
                (NAMESPACE, ACCENT) => rgb(0.2, 0.4, 1.0),
                (NAMESPACE, CONTRAST) => Value::from(1u32),
                ("org.gnome.desktop.interface", "enable-animations") => Value::from(false),
                _ => return Err(zbus::fdo::Error::Failed(key)),
            };
            OwnedValue::try_from(value).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
        }
    }

    /// The animation speed of a KDE portal without `reduced-motion`, as
    /// `ReadOne` and as `Read` give it.
    #[test]
    fn an_animation_speed_of_zero_is_less_motion() {
        for (factor, reduced) in [("0", true), ("0.0", true), ("0.5", false), ("1", false)] {
            assert_eq!(still(&Value::from(factor)), Some(reduced), "{factor}");
            let nested = Value::Value(Box::new(Value::from(factor)));
            assert_eq!(still(&nested), Some(reduced), "{factor}");
        }
        assert_eq!(still(&Value::from("fast")), None);
        assert_eq!(asked(&[None, None]), None);
        assert_eq!(asked(&[None, Some(false)]), Some(false));
    }

    /// The portal's motion, dark preference, accent and contrast arrive, then a
    /// new accent, one out of range (none), a switch to light, and the normal
    /// contrast; another setting's change is none of these.
    #[test]
    fn the_desktop_preference_is_followed() {
        let Some((_daemon, address)) = private_bus("scheme") else {
            return gelabber_testing::missing("dbus-daemon");
        };
        let portal = connection::Builder::address(address.as_str())
            .unwrap()
            .name(DESKTOP)
            .unwrap()
            .serve_at(PATH, Portal)
            .unwrap()
            .build()
            .unwrap();
        let (tx, rx) = mpsc::channel();
        watch(Some(address), move |change| tx.send(change).unwrap());
        assert_eq!(rx.recv().unwrap(), Change::ReducedMotion(true));
        assert_eq!(rx.recv().unwrap(), Change::Dark(true));
        assert_eq!(
            rx.recv().unwrap(),
            Change::Accent(Some(Color32::from_rgb(51, 102, 255)))
        );
        assert_eq!(rx.recv().unwrap(), Change::MoreContrast(true));
        let changed_in = |namespace: &str, key: &str, value: Value<'_>| {
            portal
                .emit_signal(
                    None::<&str>,
                    PATH,
                    SETTINGS,
                    "SettingChanged",
                    &(namespace, key, value),
                )
                .unwrap();
        };
        let changed = |key: &str, value: Value<'_>| changed_in(NAMESPACE, key, value);
        changed_in("org.gnome.desktop.interface", "clock-format", "24h".into());
        changed(ACCENT, rgb(1.0, 0.0, 0.0));
        assert_eq!(
            rx.recv().unwrap(),
            Change::Accent(Some(Color32::from_rgb(255, 0, 0)))
        );
        changed(ACCENT, rgb(2.0, 0.0, 0.0));
        assert_eq!(rx.recv().unwrap(), Change::Accent(None));
        changed(KEY, Value::from(2u32));
        assert_eq!(rx.recv().unwrap(), Change::Dark(false));
        changed(CONTRAST, Value::from(0u32));
        assert_eq!(rx.recv().unwrap(), Change::MoreContrast(false));
        // Animations on again; then the portal's own setting asks alone.
        let gnome = ("org.gnome.desktop.interface", "enable-animations");
        changed_in(gnome.0, gnome.1, Value::from(true));
        assert_eq!(rx.recv().unwrap(), Change::ReducedMotion(false));
        changed("reduced-motion", Value::from(1u32));
        assert_eq!(rx.recv().unwrap(), Change::ReducedMotion(true));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
