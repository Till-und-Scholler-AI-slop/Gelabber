//! The app's config directory: the one the Tauri app used up to 0.8
//! (`app_config_dir()` of the bundle identifier), so its `desktop.json` is
//! found. `GELABBER_CONFIG_DIR` replaces it (tests, parity runs).

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use parking_lot::{Condvar, Mutex};
use serde::de::DeserializeOwned;

/// The Tauri app's bundle `identifier` (up to 0.8); fixed for its installs.
pub const IDENTIFIER: &str = "io.github.till-und-scholler-ai-slop.gelabber";

/// `<config>/io.github.till-und-scholler-ai-slop.gelabber`, per platform as
/// Tauri's `app_config_dir` (dirs::config_dir): %APPDATA% on Windows,
/// Application Support on macOS, `$XDG_CONFIG_HOME` or `~/.config` else.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("GELABBER_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    // Tests that change a setting must not write into the user's own app.
    if cfg!(test) {
        return Some(test_dir().to_owned());
    }
    base_dir().map(|base| base.join(IDENTIFIER))
}

/// This test process's own directory. The start time is in its name: the
/// process ID alone comes back, and with it the settings of an older run.
fn test_dir() -> &'static Path {
    static DIR: std::sync::LazyLock<PathBuf> = std::sync::LazyLock::new(|| {
        let started = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        let (id, started) = (std::process::id(), started.as_nanos());
        std::env::temp_dir().join(format!("gelabber-ui-tests-{id}-{started}"))
    });
    &DIR
}

/// The directory the per-app directories are in (`%APPDATA%`, `~/.config`).
pub(super) fn base_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support")) // i18n-ok
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".config")))
    }
}

/// The folder of attachments fetched to open or play (GEL-271,
/// `gelabber_client::MediaCache`): the app's cache folder, which only this
/// user reads (`%LOCALAPPDATA%` on Windows, `Library/Caches` on macOS,
/// `$XDG_CACHE_HOME` or `~/.cache` else); with `GELABBER_CONFIG_DIR` and in
/// tests, in the config directory.
pub fn media_dir() -> Option<PathBuf> {
    let configured = std::env::var_os("GELABBER_CONFIG_DIR").is_some_and(|d| !d.is_empty());
    if configured || cfg!(test) {
        return config_dir().map(|dir| dir.join("media"));
    }
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| PathBuf::from(h).join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".cache")))
    };
    base.map(|base| base.join(IDENTIFIER).join("media"))
}

/// A file in the config directory.
pub fn file(name: &str) -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(name))
}

/// Writes whole or not at all (a half-written file would lose everything
/// in it). `private` files are readable by their owner only (0600).
pub fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // One partial file per write: two writers never mix their bytes.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}-{n}.partial", std::process::id()));
    let partial = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let written = options.open(&partial).and_then(|mut out| {
        // A partial file left by an older run may have wider rights.
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        out.write_all(bytes)?;
        out.sync_all()
    });
    let done = written.and_then(|()| std::fs::rename(&partial, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    done
}

/// The bytes still to write and whether the file is private.
type Job = (Vec<u8>, bool);

/// Per file, the job still to do; a file in here has its writer running.
static QUEUED: Mutex<Option<HashMap<PathBuf, Option<Job>>>> = Mutex::new(None);
static WRITTEN: Condvar = Condvar::new();

/// Writes `bytes` off the UI thread with [`write_atomic`]. One writer per
/// file takes the newest bytes queued, so writes land in order and the last
/// one wins; a change made while one is written replaces what waits.
pub fn write_latest(path: PathBuf, bytes: Vec<u8>, private: bool) {
    let mut queued = QUEUED.lock();
    let files = queued.get_or_insert_with(HashMap::new);
    let running = files.contains_key(&path);
    files.insert(path.clone(), Some((bytes, private)));
    if running {
        return;
    }
    drop(queued);
    let writer = path.clone();
    let spawned = std::thread::Builder::new()
        .name("gelabber-write".into())
        .spawn(move || write_queued(&writer));
    if let Err(e) = spawned {
        tracing::warn!(
            "{}: no thread to write it ({e}), written here",
            path.display()
        );
        write_queued(&path);
    }
}

fn write_queued(path: &Path) {
    loop {
        let next = {
            let mut queued = QUEUED.lock();
            let files = queued.get_or_insert_with(HashMap::new);
            match files.get_mut(path).and_then(Option::take) {
                Some(next) => next,
                None => {
                    files.remove(path);
                    WRITTEN.notify_all();
                    return;
                }
            }
        };
        if let Err(e) = write_atomic(path, &next.0, next.1) {
            tracing::warn!("{}: {e}", path.display());
        }
    }
}

/// Waits up to `limit` for the writes [`write_latest`] has queued; false when
/// some are still running then.
pub fn flush(limit: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + limit;
    let mut queued = QUEUED.lock();
    while queued.as_ref().is_some_and(|files| !files.is_empty()) {
        if WRITTEN.wait_until(&mut queued, deadline).timed_out() {
            return queued.as_ref().is_none_or(HashMap::is_empty);
        }
    }
    true
}

/// A JSON file of the config directory; `Null` when missing or unreadable.
pub fn read_json(name: &str) -> serde_json::Value {
    file(name)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(serde_json::Value::Null)
}

/// The JSON file at `path`, or the default without one. A file this build
/// cannot read (a hand edit, a newer version's) is set aside, so that the
/// next save does not overwrite it.
pub fn read_or_set_aside<T: DeserializeOwned + Default>(path: &Path) -> T {
    let error = match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => return value,
            Err(e) => e.to_string(),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => return T::default(),
        Err(e) => e.to_string(),
    };
    tracing::warn!("{}: {error}", path.display());
    set_aside(path);
    T::default()
}

/// Moves `path` to `<name>.unreadable` (`-2` and on when that is taken: an
/// earlier rescued copy is not replaced).
pub fn set_aside(path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let aside = (1..)
        .map(|n| match n {
            1 => path.with_file_name(format!("{name}.unreadable")),
            n => path.with_file_name(format!("{name}.unreadable-{n}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.with_file_name(format!("{name}.unreadable")));
    match std::fs::rename(path, &aside) {
        Ok(()) => tracing::warn!("{} is kept as {}", path.display(), aside.display()),
        Err(e) => tracing::warn!("{}: {e}", path.display()),
    }
}

pub fn write_json(name: &str, value: &serde_json::Value, private: bool) -> io::Result<()> {
    let path = file(name).ok_or_else(|| io::Error::other("no config directory"))?; // i18n-ok
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    write_atomic(&path, &bytes, private)
}

#[cfg(test)]
pub(crate) mod testing {
    use parking_lot::{Mutex, MutexGuard};

    static LOCK: Mutex<()> = Mutex::new(());

    /// Points `GELABBER_CONFIG_DIR` at a fresh directory for one test; the
    /// lock keeps tests that read the variable apart.
    pub struct TempConfig {
        pub dir: std::path::PathBuf,
        _guard: MutexGuard<'static, ()>,
    }

    impl TempConfig {
        pub fn new(name: &str) -> Self {
            let guard = LOCK.lock();
            let dir = std::env::temp_dir().join(format!(
                "gelabber-platform-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or_default()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            // SAFETY: tests that touch the environment hold `LOCK`.
            unsafe { std::env::set_var("GELABBER_CONFIG_DIR", &dir) };
            Self { dir, _guard: guard }
        }
    }

    impl Drop for TempConfig {
        fn drop(&mut self) {
            // SAFETY: as in `new`.
            unsafe { std::env::remove_var("GELABBER_CONFIG_DIR") };
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_files_are_the_owners_only_and_replace_whole() {
        let config = testing::TempConfig::new("paths");
        assert_eq!(config_dir().as_deref(), Some(config.dir.as_path()));
        let path = file("secret").unwrap();
        write_atomic(&path, b"one", true).unwrap();
        write_atomic(&path, b"two", true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let left = std::fs::read_dir(&config.dir).unwrap().flatten();
        assert!(
            left.into_iter()
                .all(|e| !e.file_name().to_string_lossy().ends_with(".partial"))
        );
    }

    #[test]
    fn queued_writes_land_in_order_and_the_last_one_stays() {
        let config = testing::TempConfig::new("write-latest");
        let (a, b) = (file("a.json").unwrap(), file("b.json").unwrap());
        for n in 0..300 {
            // Longer texts first: a mixed write would leave their tails.
            let text = format!("{n}{}", " ".repeat(300 - n));
            write_latest(a.clone(), text.clone().into_bytes(), false);
            write_latest(b.clone(), text.into_bytes(), true);
        }
        // Until they are written, however long that takes on a busy machine.
        while !flush(std::time::Duration::from_secs(1)) {}
        let expect = "299 ";
        assert_eq!(std::fs::read_to_string(&a).unwrap(), expect);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), expect);
        drop(config);
    }
}
