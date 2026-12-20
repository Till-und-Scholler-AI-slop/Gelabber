//! "Mit dem System starten" (GEL-253): the entry the system starts the app
//! from at sign-in. The switch shows what the system has, read each time:
//! on Linux `gelabber.desktop` in the XDG autostart directory, on Windows
//! the value `Gelabber` in the user's Run key, which Task Manager may have
//! switched off. In a Flatpak the Background portal writes the entry, which
//! the sandbox cannot read; there `desktop.json` keeps what it granted.

use std::path::{Path, PathBuf};

/// The argument the entry starts the app with ([`super::settings::start_options`]).
pub const ARGUMENT: &str = "--autostart";

/// The entry's name: the Run key's value, the autostart file's name.
const NAME: &str = "Gelabber";
const FILE: &str = "gelabber.desktop";
/// Where the Arch package installs the program; `/usr/bin/gelabber` links it.
const PACKAGED: &str = "/opt/gelabber/gelabber";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    On,
    /// Windows: the entry is there, but switched off in Task Manager's
    /// startup apps. It stays so; Task Manager switches it on again.
    SwitchedOff,
}

/// Where this system keeps the entry.
enum Place {
    /// An autostart directory (Linux; tests on every system).
    Directory(PathBuf),
    /// The Background portal (Flatpak).
    #[cfg(target_os = "linux")]
    Portal,
    /// The user's Run key (Windows).
    #[cfg(windows)]
    Run,
}

fn place() -> Option<Place> {
    // Tests must not start the developer's app at the next sign-in.
    if cfg!(test) {
        return super::paths::config_dir().map(|dir| Place::Directory(dir.join("autostart")));
    }
    #[cfg(windows)]
    return Some(Place::Run);
    #[cfg(target_os = "linux")]
    {
        if super::flatpak() {
            return Some(Place::Portal);
        }
        super::paths::base_dir().map(|dir| Place::Directory(dir.join("autostart")))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

/// The system can start the app (not on macOS, which only developers run).
pub fn supported() -> bool {
    place().is_some()
}

/// What the system has now.
pub fn status() -> Result<Status, String> {
    match place() {
        None => Ok(Status::Off),
        Some(Place::Directory(dir)) => Ok(directory::status(&dir)),
        #[cfg(target_os = "linux")]
        Some(Place::Portal) => Ok(if super::settings::portal_autostart() {
            Status::On
        } else {
            Status::Off
        }),
        #[cfg(windows)]
        Some(Place::Run) => Ok(run::status(&run::System)),
    }
}

/// Writes or removes the entry; what the system has then. The portal may
/// ask the user first, so this can take a while.
pub fn set(on: bool) -> Result<Status, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    match place() {
        None => Err("no autostart on this system".into()), // i18n-ok
        Some(Place::Directory(dir)) => {
            directory::set(&dir, on.then(|| exec(&exe)).transpose()?.as_deref())
        }
        #[cfg(target_os = "linux")]
        Some(Place::Portal) => {
            let granted = portal::request(on, &exe)?;
            super::settings::set_portal_autostart(granted)?;
            match (on, granted) {
                (true, false) => Err(gelabber_i18n::settings::app_autostart_refused().into()),
                _ => status(),
            }
        }
        #[cfg(windows)]
        Some(Place::Run) => run::set(&mut run::System, on.then(|| run::value(&exe))),
    }
}

/// At start: an entry that starts another copy of the program (a tarball
/// moved, an install elsewhere) is pointed at this one.
pub fn refresh() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let refreshed = match place() {
        Some(Place::Directory(dir)) => match exec(&exe) {
            Ok(exec) => directory::refresh(&dir, &exec),
            Err(_) => Ok(()),
        },
        #[cfg(windows)]
        Some(Place::Run) => run::refresh(&mut run::System, &run::value(&exe)),
        _ => Ok(()),
    };
    if let Err(e) = refreshed {
        tracing::warn!("autostart: pointing the entry at this program: {e}");
    }
}

/// The desktop entry's `Exec`: the command for the Arch package's program,
/// the full path for any other, quoted as the Desktop Entry spec asks.
fn exec(exe: &Path) -> Result<String, String> {
    if exe == Path::new(PACKAGED) {
        return Ok(format!("gelabber {ARGUMENT}"));
    }
    let path = exe.to_str().ok_or("the program's path is no UTF-8")?; // i18n-ok
    if path.contains(['\n', '\r']) {
        return Err("the program's path has a line break".into()); // i18n-ok
    }
    let mut quoted = String::from('"');
    for c in path.chars() {
        match c {
            // Escaped for the quoting, then the backslash for the string.
            '"' | '`' | '$' => quoted.push_str(&format!("\\\\{c}")),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    Ok(format!("{quoted} {ARGUMENT}"))
}

/// `gelabber.desktop` in an autostart directory.
mod directory {
    use std::path::Path;

    use super::{FILE, Status};

    /// A file for the desktop, not text for people.
    const ENTRY: [&str; 6] = [
        "[Desktop Entry]",
        "Type=Application",
        "Name=Gelabber",
        "Icon=gelabber",
        "Terminal=false",
        "X-GNOME-Autostart-enabled=true",
    ];

    pub(super) fn entry(exec: &str) -> String {
        let mut text = ENTRY.join("\n");
        text.push_str(&format!("\nExec={exec}\n"));
        text
    }

    /// On unless the desktop's own settings switched the file off.
    pub(super) fn status(dir: &Path) -> Status {
        let Ok(text) = std::fs::read_to_string(dir.join(FILE)) else {
            return Status::Off;
        };
        let off = text
            .lines()
            .map(str::trim)
            .any(|l| l == "Hidden=true" || l == "X-GNOME-Autostart-enabled=false");
        if off { Status::Off } else { Status::On }
    }

    /// `exec`: write the entry; `None`: remove it.
    pub(super) fn set(dir: &Path, exec: Option<&str>) -> Result<Status, String> {
        let path = dir.join(FILE);
        let done = match exec {
            Some(exec) => {
                crate::platform::paths::write_atomic(&path, entry(exec).as_bytes(), false)
            }
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                done => done,
            },
        };
        done.map_err(|e| e.to_string())?;
        Ok(status(dir))
    }

    pub(super) fn refresh(dir: &Path, exec: &str) -> Result<(), String> {
        let Ok(text) = std::fs::read_to_string(dir.join(FILE)) else {
            return Ok(());
        };
        let current = text.lines().any(|l| l.strip_prefix("Exec=") == Some(exec));
        if status(dir) == Status::On && !current {
            set(dir, Some(exec))?;
        }
        Ok(())
    }
}

/// The value `Gelabber` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
#[cfg_attr(not(windows), allow(dead_code))]
mod run {
    use std::path::Path;

    use super::{ARGUMENT, NAME, Status};

    /// The keys the entry lives in, behind a trait for the tests.
    pub(super) trait Registry {
        /// The Run key's value.
        fn value(&self, name: &str) -> Option<String>;
        fn set_value(&mut self, name: &str, value: &str) -> Result<(), String>;
        fn delete_value(&mut self, name: &str) -> Result<(), String>;
        /// Task Manager's switch (`Explorer\StartupApproved\Run`): its
        /// first byte is odd when switched off.
        fn approved(&self, name: &str) -> Option<Vec<u8>>;
    }

    pub(super) fn value(exe: &Path) -> String {
        format!("\"{}\" {ARGUMENT}", exe.display())
    }

    pub(super) fn status(registry: &dyn Registry) -> Status {
        if registry.value(NAME).is_none() {
            return Status::Off;
        }
        match registry.approved(NAME).and_then(|b| b.first().copied()) {
            Some(first) if first & 1 == 1 => Status::SwitchedOff,
            _ => Status::On,
        }
    }

    /// Task Manager's switch stays as the user set it.
    pub(super) fn set(
        registry: &mut dyn Registry,
        value: Option<String>,
    ) -> Result<Status, String> {
        match value {
            Some(value) => registry.set_value(NAME, &value)?,
            None => registry.delete_value(NAME)?,
        }
        Ok(status(registry))
    }

    pub(super) fn refresh(registry: &mut dyn Registry, value: &str) -> Result<(), String> {
        match registry.value(NAME) {
            Some(current) if current != value => registry.set_value(NAME, value),
            _ => Ok(()),
        }
    }

    #[cfg(windows)]
    pub(super) struct System;

    #[cfg(windows)]
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    #[cfg(windows)]
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    #[cfg(windows)]
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// `RegGetValueW` of `HKCU\<key>`, as bytes; `None` when it is missing.
    #[cfg(windows)]
    fn read(key: &str, name: &str, kind: u32) -> Option<Vec<u8>> {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegGetValueW};
        let (key, name) = (wide(key), wide(name));
        let mut size = 0u32;
        // SAFETY: NUL-terminated strings that outlive the call; a null
        // buffer asks for the size.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                kind,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if status != 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        // SAFETY: as above; `data` holds `size` bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                kind,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        (status == 0).then(|| {
            data.truncate(size as usize);
            data
        })
    }

    #[cfg(windows)]
    impl Registry for System {
        fn value(&self, name: &str) -> Option<String> {
            use windows_sys::Win32::System::Registry::RRF_RT_REG_SZ;
            let bytes = read(RUN, name, RRF_RT_REG_SZ)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&u| u != 0)
                .collect();
            Some(String::from_utf16_lossy(&units))
        }

        fn set_value(&mut self, name: &str, value: &str) -> Result<(), String> {
            use windows_sys::Win32::System::Registry::{
                HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW,
            };
            let (key, name, value) = (wide(RUN), wide(name), wide(value));
            // SAFETY: NUL-terminated strings that outlive the call; the
            // size is the value's in bytes, with its NUL.
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            };
            if status == 0 {
                Ok(())
            } else {
                Err(std::io::Error::from_raw_os_error(status as i32).to_string())
            }
        }

        fn delete_value(&mut self, name: &str) -> Result<(), String> {
            use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
            use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};
            let (key, name) = (wide(RUN), wide(name));
            // SAFETY: NUL-terminated strings that outlive the call.
            let status =
                unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
            if status == 0 || status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(std::io::Error::from_raw_os_error(status as i32).to_string())
            }
        }

        fn approved(&self, name: &str) -> Option<Vec<u8>> {
            use windows_sys::Win32::System::Registry::RRF_RT_REG_BINARY;
            read(APPROVED, name, RRF_RT_REG_BINARY)
        }
    }
}

/// `org.freedesktop.portal.Background.RequestBackground`.
#[cfg(target_os = "linux")]
mod portal {
    use std::collections::HashMap;
    use std::path::Path;

    use zbus::blocking::{MessageIterator, connection};
    use zbus::message::Type;
    use zbus::zvariant::{OwnedValue, Value};

    use super::ARGUMENT;

    const DESKTOP: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const REQUEST: &str = "org.freedesktop.portal.Request";

    /// Whether the portal lets the app start with the system now.
    pub(super) fn request(autostart: bool, exe: &Path) -> Result<bool, String> {
        let failed = |e: zbus::Error| e.to_string();
        let conn = connection::Builder::session()
            .map_err(failed)?
            .build()
            .map_err(failed)?;
        let sender = conn
            .unique_name()
            .ok_or("no D-Bus name")? // i18n-ok
            .trim_start_matches(':')
            .replace('.', "_");
        let token = "gelabber_autostart";
        let path = format!("{PATH}/request/{sender}/{token}");
        // Subscribed before the call, so the answer cannot come first.
        let rule = zbus::MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(REQUEST)
            .map_err(failed)?
            .member("Response")
            .map_err(failed)?
            .path(path.as_str())
            .map_err(failed)?
            .build();
        let mut answers = MessageIterator::for_match_rule(rule, &conn, None).map_err(failed)?;
        // The command in the sandbox: the program's own name.
        let command = exe
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("gelabber");
        let options: HashMap<&str, Value<'_>> = HashMap::from([
            ("handle_token", Value::from(token)),
            (
                "reason",
                Value::from(gelabber_i18n::settings::app_autostart_reason()),
            ),
            ("autostart", Value::from(autostart)),
            ("commandline", Value::from(vec![command, ARGUMENT])),
            ("dbus-activatable", Value::from(false)),
        ]);
        conn.call_method(
            Some(DESKTOP),
            PATH,
            Some("org.freedesktop.portal.Background"),
            "RequestBackground",
            &("", options),
        )
        .map_err(failed)?;
        let message = answers
            .next()
            .ok_or("the portal did not answer")? // i18n-ok
            .map_err(failed)?;
        let (code, results): (u32, HashMap<String, OwnedValue>) =
            message.body().deserialize().map_err(failed)?;
        if code != 0 {
            return Ok(false);
        }
        Ok(results
            .get("autostart")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    #[test]
    fn the_entry_starts_this_program_quoted_or_the_packaged_command() {
        assert_eq!(exec(Path::new(PACKAGED)).unwrap(), "gelabber --autostart");
        assert_eq!(
            exec(Path::new("/home/lena/Gelabber 0.27/gelabber")).unwrap(),
            "\"/home/lena/Gelabber 0.27/gelabber\" --autostart"
        );
        // The spec's quoting, then its string escapes; `%` is a field code.
        assert_eq!(
            exec(Path::new(r#"/opt/a"b$c\d%e/gelabber"#)).unwrap(),
            r#""/opt/a\\"b\\$c\\\\d%%e/gelabber" --autostart"#
        );
        assert!(exec(Path::new("/opt/a\nb/gelabber")).is_err());
    }

    /// Written and removed in the directory; the desktop's own switch in
    /// the file counts, and a moved program is followed at the next start.
    #[test]
    fn the_autostart_file_is_what_the_switch_shows() {
        let config = TempConfig::new("autostart-file");
        let dir = config.dir.join("autostart");
        assert_eq!(status(), Ok(Status::Off));
        assert_eq!(
            directory::set(&dir, Some("gelabber --autostart")),
            Ok(Status::On)
        );
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(text.starts_with("[Desktop Entry]\n"), "{text}");
        assert!(text.contains("\nExec=gelabber --autostart\n"), "{text}");
        assert_eq!(status(), Ok(Status::On));

        directory::refresh(&dir, "\"/new/gelabber\" --autostart").unwrap();
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(
            text.contains("\nExec=\"/new/gelabber\" --autostart\n"),
            "{text}"
        );

        std::fs::write(
            dir.join(FILE),
            directory::entry("gelabber") + "Hidden=true\n",
        )
        .unwrap();
        assert_eq!(status(), Ok(Status::Off));
        // Switched off by the desktop: left as it is.
        directory::refresh(&dir, "\"/other\" --autostart").unwrap();
        assert!(
            std::fs::read_to_string(dir.join(FILE))
                .unwrap()
                .contains("Hidden=true")
        );

        assert_eq!(set(true), Ok(Status::On));
        assert_eq!(set(false), Ok(Status::Off));
        assert!(!dir.join(FILE).exists());
        assert_eq!(set(false), Ok(Status::Off), "removing twice is no error");
    }

    #[derive(Default)]
    struct FakeRegistry {
        run: std::collections::HashMap<String, String>,
        approved: std::collections::HashMap<String, Vec<u8>>,
        refuse: bool,
    }

    impl run::Registry for FakeRegistry {
        fn value(&self, name: &str) -> Option<String> {
            self.run.get(name).cloned()
        }
        fn set_value(&mut self, name: &str, value: &str) -> Result<(), String> {
            if self.refuse {
                return Err("Zugriff verweigert".into());
            }
            self.run.insert(name.into(), value.into());
            Ok(())
        }
        fn delete_value(&mut self, name: &str) -> Result<(), String> {
            self.run.remove(name);
            Ok(())
        }
        fn approved(&self, name: &str) -> Option<Vec<u8>> {
            self.approved.get(name).cloned()
        }
    }

    #[test]
    fn the_run_value_starts_this_program_and_task_managers_switch_stays() {
        let exe = Path::new(r"C:\Users\Lena Weiß\AppData\Local\Gelabber\gelabber.exe");
        let value = run::value(exe);
        assert_eq!(
            value,
            r#""C:\Users\Lena Weiß\AppData\Local\Gelabber\gelabber.exe" --autostart"#
        );
        let mut registry = FakeRegistry::default();
        assert_eq!(run::status(&registry), Status::Off);
        assert_eq!(run::set(&mut registry, Some(value.clone())), Ok(Status::On));
        assert_eq!(registry.run["Gelabber"], value);

        // Task Manager's "Deaktivieren", then "Aktivieren".
        registry
            .approved
            .insert("Gelabber".into(), vec![3, 0, 0, 0]);
        assert_eq!(run::status(&registry), Status::SwitchedOff);
        assert_eq!(
            run::set(&mut registry, Some(value.clone())),
            Ok(Status::SwitchedOff)
        );
        assert_eq!(registry.approved["Gelabber"], [3, 0, 0, 0]);
        registry
            .approved
            .insert("Gelabber".into(), vec![2, 0, 0, 0]);
        assert_eq!(run::status(&registry), Status::On);

        // Another install's program: this one from the next start on.
        run::refresh(&mut registry, r#""D:\Gelabber\gelabber.exe" --autostart"#).unwrap();
        assert_eq!(
            registry.run["Gelabber"],
            r#""D:\Gelabber\gelabber.exe" --autostart"#
        );

        assert_eq!(run::set(&mut registry, None), Ok(Status::Off));
        run::refresh(&mut registry, &value).unwrap();
        assert_eq!(
            run::status(&registry),
            Status::Off,
            "no entry, none written"
        );

        registry.refuse = true;
        assert!(run::set(&mut registry, Some(value)).is_err());
        assert_eq!(run::status(&registry), Status::Off);
    }
}
