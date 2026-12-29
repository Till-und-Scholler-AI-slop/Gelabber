//! `desktop.json`, as the Tauri app wrote it (its `Settings`): the chosen
//! server and close-to-tray; since GEL-253 also starting in the background
//! and drawing without the graphics card. Keys this app does not know stay
//! as they are.

use serde_json::{Map, Value};

const FILE: &str = "desktop.json";

fn load() -> Map<String, Value> {
    match super::paths::read_json(FILE) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The copy of a `desktop.json` that could not be read as settings.
const DAMAGED: &str = "desktop.json.bak";

/// A file that is no settings (a typo by hand) is copied to [`DAMAGED`]
/// before a change replaces it. `Err` for one that cannot be read or copied:
/// it stays as it is.
fn keep_damaged() -> std::io::Result<()> {
    let Some(path) = super::paths::file(FILE) else {
        return Ok(());
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if bytes.is_empty() || serde_json::from_slice::<Map<String, Value>>(&bytes).is_ok() {
        return Ok(());
    }
    let copy = path.with_file_name(DAMAGED);
    tracing::warn!("{FILE} is damaged, kept as {}", copy.display());
    std::fs::write(copy, bytes)
}

fn change(edit: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    keep_damaged().map_err(|e| e.to_string())?;
    let mut map = load();
    edit(&mut map);
    super::paths::write_json(FILE, &Value::Object(map), false).map_err(|e| e.to_string())
}

/// The remembered server, as the setup screen stored it.
pub fn server() -> Option<String> {
    load()
        .get("server")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub fn set_server(origin: &str) -> Result<(), String> {
    change(|m| {
        m.insert("server".into(), Value::String(origin.to_owned()));
    })
}

/// Closing the window hides it in the tray; off by default.
pub fn close_to_tray() -> bool {
    flag("close_to_tray")
}

pub fn set_close_to_tray(enabled: bool) -> Result<(), String> {
    set_flag("close_to_tray", enabled)
}

fn flag(key: &str) -> bool {
    load().get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn set_flag(key: &str, enabled: bool) -> Result<(), String> {
    change(|m| {
        m.insert(key.into(), Value::Bool(enabled));
    })
}

/// "Im Hintergrund starten": a start by the system keeps the window in the
/// tray; off by default.
pub fn start_hidden() -> bool {
    flag("start_hidden")
}

pub fn set_start_hidden(enabled: bool) -> Result<(), String> {
    set_flag("start_hidden", enabled)
}

/// "Ohne Grafikkarte zeichnen", from the next start on; off by default.
pub fn software_render() -> bool {
    flag("software_render")
}

pub fn set_software_render(enabled: bool) -> Result<(), String> {
    set_flag("software_render", enabled)
}

/// Flatpak: whether the Background portal last let the app start with the
/// system. The sandbox cannot read the entry the portal wrote.
pub fn portal_autostart() -> bool {
    flag("portal_autostart")
}

pub fn set_portal_autostart(enabled: bool) -> Result<(), String> {
    set_flag("portal_autostart", enabled)
}

/// The start options besides `--server`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartOptions {
    /// `--autostart`: the system started the app at sign-in
    /// (`autostart::ARGUMENT`).
    pub autostart: bool,
    /// `--software-render`: this start draws without the graphics card,
    /// whatever the setting says.
    pub software_render: bool,
}

/// Like `--server`, a start by a link reads none of them.
pub fn start_options(args: &[String]) -> StartOptions {
    if link_argument(args).is_some() {
        return StartOptions::default();
    }
    let has = |option: &str| args.iter().any(|a| a == option);
    StartOptions {
        autostart: has(super::autostart::ARGUMENT),
        software_render: has("--software-render"),
    }
}

/// The Tauri app's choice, first match wins: `--server <url>` (or
/// `--server=<url>`), `GELABBER_SERVER`, then `desktop.json`. A start by a
/// link reads no `--server`: the link is someone else's text, which the
/// system puts on the command line.
pub fn configured_server(args: &[String], env: Option<String>) -> Option<String> {
    let args = if link_argument(args).is_some() {
        &[]
    } else {
        args
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--server" {
            return args.next().cloned();
        }
        if let Some(value) = arg.strip_prefix("--server=") {
            return Some(value.to_owned());
        }
    }
    env.filter(|v| !v.is_empty()).or_else(server)
}

/// The `gelabber://` link the system started the app with (GEL-312):
/// gelabber.desktop's `%U`, the installer's `"%1"`.
pub fn link_argument(args: &[String]) -> Option<&str> {
    let scheme = format!("{}:", crate::links::SCHEME);
    args.iter()
        .find(|a| {
            a.get(..scheme.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(&scheme))
        })
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    #[test]
    fn the_tauri_apps_file_keeps_its_other_keys() {
        let config = TempConfig::new("settings");
        std::fs::write(
            config.dir.join(FILE),
            r#"{"server":"https://old.example","close_to_tray":true,"future":1}"#,
        )
        .unwrap();
        assert_eq!(server().as_deref(), Some("https://old.example"));
        assert!(close_to_tray());
        set_server("https://chat.example").unwrap();
        set_close_to_tray(false).unwrap();
        let back: Value =
            serde_json::from_slice(&std::fs::read(config.dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(back["server"], "https://chat.example");
        assert_eq!(back["close_to_tray"], false);
        assert_eq!(back["future"], 1);
    }

    /// A typo by hand: the next change starts a new file, and what was in
    /// the old one is still there to repair.
    #[test]
    fn a_damaged_file_is_kept_beside_the_new_one() {
        let config = TempConfig::new("settings-damaged");
        let damaged = r#"{"server":"https://chat.example",}"#;
        std::fs::write(config.dir.join(FILE), damaged).unwrap();
        set_close_to_tray(true).unwrap();
        assert!(close_to_tray());
        let kept = || std::fs::read_to_string(config.dir.join(DAMAGED)).unwrap();
        assert_eq!(kept(), damaged);
        // The new file is in order: no copy of it replaces the old one.
        set_close_to_tray(false).unwrap();
        assert_eq!(kept(), damaged);
    }

    #[test]
    fn argument_then_environment_then_file() {
        let _config = TempConfig::new("precedence");
        set_server("https://file.example").unwrap();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let env = Some("https://env.example".to_owned());
        assert_eq!(
            configured_server(&args(&["--server", "https://arg.example"]), env.clone()).as_deref(),
            Some("https://arg.example")
        );
        assert_eq!(
            configured_server(&args(&["--server=https://eq.example"]), env.clone()).as_deref(),
            Some("https://eq.example")
        );
        assert_eq!(
            configured_server(&args(&[]), env).as_deref(),
            Some("https://env.example")
        );
        assert_eq!(
            configured_server(&args(&[]), Some(String::new())).as_deref(),
            Some("https://file.example")
        );
    }

    #[test]
    fn the_start_options_and_their_defaults() {
        let _config = TempConfig::new("start-options");
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(start_options(&args(&[])), StartOptions::default());
        assert_eq!(
            start_options(&args(&["--autostart", "--server", "https://a.example"])),
            StartOptions {
                autostart: true,
                software_render: false
            }
        );
        assert_eq!(
            start_options(&args(&["--software-render"])),
            StartOptions {
                autostart: false,
                software_render: true
            }
        );
        // A link's start opens its window, drawn as the settings say.
        let link = "gelabber://chat.example.org/invite/Ab3x";
        assert_eq!(
            start_options(&args(&[link, "--autostart", "--software-render"])),
            StartOptions::default()
        );
        assert!(!start_hidden() && !software_render() && !portal_autostart());
        set_start_hidden(true).unwrap();
        set_software_render(true).unwrap();
        assert!(start_hidden() && software_render() && !close_to_tray());
    }

    /// The system hands the link over as an argument; it never chooses
    /// the server, nor do the other arguments of such a start.
    #[test]
    fn a_link_is_an_argument_of_its_own() {
        let _config = TempConfig::new("link-argument");
        set_server("https://file.example").unwrap();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let link = "gelabber://chat.example.org/invite/Ab3x";
        assert_eq!(link_argument(&args(&[link])), Some(link));
        assert_eq!(
            link_argument(&args(&[
                "--server",
                "https://a.example",
                "GELABBER://x/invite/y"
            ])),
            Some("GELABBER://x/invite/y")
        );
        assert_eq!(
            link_argument(&args(&["--server", "https://a.example"])),
            None
        );
        assert_eq!(link_argument(&args(&["gelabbe"])), None);
        assert_eq!(
            configured_server(&args(&[link]), None).as_deref(),
            Some("https://file.example")
        );
        for injected in [
            [link, "--server", "https://evil.example"],
            ["--server", "https://evil.example", link],
        ] {
            assert_eq!(
                configured_server(&args(&injected), None).as_deref(),
                Some("https://file.example"),
                "{injected:?}"
            );
        }
    }
}
