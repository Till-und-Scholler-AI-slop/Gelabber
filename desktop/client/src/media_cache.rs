//! Attachments fetched to disk to open in another program or to play here
//! (GEL-271): one folder that only this user can read, a file per
//! attachment under its own name, at most [`LIMIT`] kept.
//!
//! Layout: `<folder>/<attachment id>/<safe file name>`, so the program that
//! opens it sees the file's own name and kind. A download is a hidden
//! partial file in the same folder until it is complete
//! ([`Http::download_to`]); only complete files count and are ever reused.
//! Which file was used last is kept in memory: the app empties the folder
//! at every start and on sign-out ([`MediaCache::clear`]), so files from an
//! earlier run are only those another program kept open, and they go first.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::{Mutex, RwLock};
use uuid::Uuid;

use crate::http::{Download, DownloadError, Http, Progress};

/// How much the folder keeps after a download: 500 MB.
pub const LIMIT: u64 = 500 * 1024 * 1024;

/// The folder of fetched attachments; cheap to clone, the clones share it.
/// Without a folder ([`Self::set_folder`]) every fetch fails.
#[derive(Clone)]
pub struct MediaCache {
    shared: Arc<Shared>,
}

struct Shared {
    folder: RwLock<Option<PathBuf>>,
    limit: u64,
    /// Counts [`MediaCache::clear`]s: a download begun before one keeps
    /// nothing.
    cleared: AtomicU64,
    used: Mutex<Used>,
}

/// When each file was last fetched or reused, as a running count.
#[derive(Default)]
struct Used {
    clock: u64,
    at: HashMap<PathBuf, u64>,
}

/// Why [`MediaCache::fetch`] has no file.
#[derive(Debug, thiserror::Error, Clone)]
pub enum FetchError {
    #[error(transparent)]
    Download(#[from] DownloadError),
    /// [`MediaCache::clear`] ran while it loaded (a sign-out): nothing was
    /// kept, and there is nothing to tell.
    #[error("the media cache was cleared")] // i18n-ok: never shown
    Cleared,
}

impl Default for MediaCache {
    fn default() -> Self {
        Self::with_limit(None, LIMIT)
    }
}

impl MediaCache {
    fn with_limit(folder: Option<PathBuf>, limit: u64) -> Self {
        Self {
            shared: Arc::new(Shared {
                folder: RwLock::new(folder),
                limit,
                cleared: AtomicU64::new(0),
                used: Mutex::default(),
            }),
        }
    }

    /// Where the files go from now on; the app's cache folder, set once
    /// at start.
    pub fn set_folder(&self, folder: PathBuf) {
        *self.shared.folder.write() = Some(folder);
    }

    /// Where the files go; none until it is set.
    pub fn folder(&self) -> Option<PathBuf> {
        self.shared.folder.read().clone()
    }

    /// The attachment `id` as a file on disk, named `filename` (made safe,
    /// [`safe_file_name`]): the one already there, which counts as just
    /// used, else streamed from the server (`Download::File`'s cap) with
    /// `progress` hearing of each piece. Dropping the future cancels the
    /// download and leaves no partial file. After a download the least
    /// recently used other files go until the folder holds at most
    /// [`LIMIT`]; one that cannot be deleted (another program still has it
    /// open) stays for the next time.
    pub async fn fetch(
        &self,
        http: &Http,
        id: Uuid,
        filename: &str,
        progress: impl FnMut(Progress),
    ) -> Result<PathBuf, FetchError> {
        let cleared = self.shared.cleared.load(Ordering::Acquire);
        let folder = self.folder().ok_or_else(|| {
            DownloadError::File("no folder for fetched files".into()) // i18n-ok
        })?;
        let target = folder.join(id.to_string()).join(safe_file_name(filename));
        if target.is_file() {
            self.used(&target);
            return Ok(target);
        }
        let file = |e: io::Error| FetchError::Download(DownloadError::File(e.to_string()));
        private_folder(&folder).map_err(file)?;
        private_folder(target.parent().unwrap_or(&folder)).map_err(file)?;
        let path = format!("/api/attachments/{id}");
        let loaded = http
            .download_to(&path, &target, Download::File, progress)
            .await;
        if self.shared.cleared.load(Ordering::Acquire) != cleared {
            if loaded.is_ok() {
                let _ = std::fs::remove_file(&target);
            }
            return Err(FetchError::Cleared);
        }
        loaded?;
        private_file(&target).map_err(file)?;
        self.used(&target);
        self.evict(&folder, &target);
        Ok(target)
    }

    /// Deletes every file of the folder; one that another program still
    /// has open stays. A download on its way keeps nothing.
    pub fn clear(&self) {
        self.shared.cleared.fetch_add(1, Ordering::AcqRel);
        self.shared.used.lock().at.clear();
        let Some(folder) = self.folder() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // One file still open must not keep the others.
            if let Ok(files) = std::fs::read_dir(&path) {
                for file in files.flatten() {
                    remove(&file.path());
                }
                let _ = std::fs::remove_dir(&path);
            } else {
                remove(&path);
            }
        }
    }

    fn used(&self, path: &Path) {
        let mut used = self.shared.used.lock();
        used.clock += 1;
        let now = used.clock;
        used.at.insert(path.to_owned(), now);
    }

    /// Deletes the least recently used files other than `keep` until the
    /// complete ones take at most the limit.
    fn evict(&self, folder: &Path, keep: &Path) {
        let mut files = complete_files(folder);
        let mut total: u64 = files.iter().map(|(_, len)| len).sum();
        if total <= self.shared.limit {
            return;
        }
        {
            let used = self.shared.used.lock();
            files.sort_by_cached_key(|(path, _)| {
                (used.at.get(path).copied().unwrap_or(0), path.clone())
            });
        }
        for (path, len) in files {
            if total <= self.shared.limit {
                break;
            }
            if path == keep {
                continue;
            }
            if remove(&path) {
                total -= len;
                self.shared.used.lock().at.remove(&path);
            }
        }
    }
}

/// The complete files of the folder and their sizes: not the hidden
/// partial ones of downloads on their way.
fn complete_files(folder: &Path) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| std::fs::read_dir(entry.path()).ok())
        .flat_map(|files| files.flatten())
        .filter(|file| !file.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|file| {
            let meta = file.metadata().ok()?;
            meta.is_file().then(|| (file.path(), meta.len()))
        })
        .collect()
}

/// Whether the file is gone; one still open elsewhere (Windows) stays.
fn remove(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(e) => {
            tracing::debug!("media cache: {} stays: {e}", path.display());
            false
        }
    }
}

/// Creates `dir` for its owner only (0700 on Unix; on Windows the user's
/// local app data is theirs alone), and narrows one an older run made.
fn private_folder(dir: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700).create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    builder.create(dir)
}

/// The file for its owner only (0600 on Unix).
fn private_file(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// The longest file name [`safe_file_name`] gives, in bytes.
const MAX_NAME: usize = 200;
/// An extension longer than this is no file type and may be cut.
const MAX_EXTENSION: usize = 16;

/// Without spaces around, dots at its end or at its start.
fn trimmed(name: &str) -> &str {
    name.trim().trim_end_matches('.').trim_start_matches('.')
}

/// The first characters of `text` that fit in `bytes`.
fn cut(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A file name from the server as a name on this system: no path, nothing
/// Windows refuses, no leading dot, never empty. The save dialog suggests
/// it too.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = trimmed(&cleaned);
    // 200 bytes, not characters: file systems count bytes (255 at most),
    // and " (2)" may still follow. A long name loses the end of its stem,
    // never its extension: the type the row was checked by and the program
    // that opens it go by the extension (GEL-271).
    let shortened = match cleaned.rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() && kind.len() <= MAX_EXTENSION => {
            format!("{}.{kind}", cut(stem, MAX_NAME - 1 - kind.len()))
        }
        _ => cut(cleaned, MAX_NAME).to_owned(),
    };
    let cleaned = trimmed(&shortened);
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if cleaned.is_empty() {
        "Download".to_owned()
    } else if reserved {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::mpsc;

    use super::*;

    /// Sends the first 100 of its 1000 bytes, the rest when the test says.
    const HELD: Uuid = Uuid::from_u128(0x4e1d);
    const A: Uuid = Uuid::from_u128(0xa);
    const B: Uuid = Uuid::from_u128(0xb);
    const C: Uuid = Uuid::from_u128(0xc);
    const D: Uuid = Uuid::from_u128(0xd);

    struct Server {
        http: Http,
        /// The paths asked for, in order.
        asked: Arc<Mutex<Vec<String>>>,
        /// Sends the rest of [`HELD`].
        release: mpsc::Sender<()>,
    }

    /// Serves attachment `id` as `size(id)` bytes.
    fn serve(size: impl Fn(Uuid) -> usize + Send + Sync + 'static) -> Server {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (release, held) = mpsc::channel::<()>();
        let (log, held, size) = (asked.clone(), Arc::new(Mutex::new(held)), Arc::new(size));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (log, held, size) = (log.clone(), held.clone(), size.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                    log.lock().push(path.clone());
                    let id: Uuid = path.rsplit('/').next().unwrap().parse().unwrap();
                    let len = if id == HELD { 1000 } else { size(id) };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(head.as_bytes());
                    if id == HELD {
                        let _ = stream.write_all(&[b'x'; 100]);
                        let _ = stream.flush();
                        // Until released; dropping the server ends it.
                        if held.lock().recv().is_err() {
                            return;
                        }
                        let _ = stream.write_all(&[b'x'; 900]);
                    } else {
                        let _ = stream.write_all(&vec![b'x'; len]);
                    }
                });
            }
        });
        Server {
            http: Http::new(&base).unwrap(),
            asked,
            release,
        }
    }

    fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("gelabber-media-{}", Uuid::new_v4()))
    }

    /// Every file under `folder`, partial ones too.
    fn files(folder: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match std::fs::read_dir(entry.path()) {
                Ok(inner) => out.extend(inner.flatten().map(|f| f.path())),
                Err(_) => out.push(entry.path()),
            }
        }
        out.sort();
        out
    }

    fn fetch(cache: &MediaCache, server: &Server, id: Uuid, name: &str) -> PathBuf {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime
            .block_on(cache.fetch(&server.http, id, name, |_| {}))
            .unwrap()
    }

    /// The file is the attachment's own name in a folder of its own, so
    /// the program that opens it knows its kind; a second fetch is the same
    /// file without a download.
    #[test]
    fn a_fetched_file_keeps_its_name_and_is_reused() {
        let server = serve(|_| 40);
        let dir = folder();
        let cache = MediaCache::with_limit(Some(dir.clone()), LIMIT);
        let path = fetch(&cache, &server, A, "Urlaub 2026.mp4");
        assert_eq!(path, dir.join(A.to_string()).join("Urlaub 2026.mp4"));
        assert_eq!(std::fs::read(&path).unwrap(), vec![b'x'; 40]);
        assert_eq!(fetch(&cache, &server, A, "Urlaub 2026.mp4"), path);
        assert_eq!(server.asked.lock().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Past the limit the files used longest ago go first, and a file
    /// fetched again counts as just used.
    #[test]
    fn the_least_recently_used_files_go_past_the_limit() {
        let server = serve(|_| 40);
        let dir = folder();
        let cache = MediaCache::with_limit(Some(dir.clone()), 100);
        let a = fetch(&cache, &server, A, "a.mp4");
        let b = fetch(&cache, &server, B, "b.mp4");
        fetch(&cache, &server, A, "a.mp4");
        let c = fetch(&cache, &server, C, "c.mp4");
        assert_eq!(files(&dir), vec![a, c.clone()]);
        let d = fetch(&cache, &server, D, "d.mp4");
        assert_eq!(files(&dir), vec![c, d]);
        assert!(!b.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file larger than the limit stays: it is what was asked for.
    #[test]
    fn the_file_just_fetched_stays_however_large() {
        let server = serve(|id| if id == B { 150 } else { 40 });
        let dir = folder();
        let cache = MediaCache::with_limit(Some(dir.clone()), 100);
        fetch(&cache, &server, A, "a.mp4");
        let big = fetch(&cache, &server, B, "big.mkv");
        assert_eq!(files(&dir), vec![big]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Dropping the fetch ends the download and leaves no file, partial
    /// or whole; the next fetch downloads again.
    #[test]
    fn a_cancelled_download_leaves_nothing() {
        let server = serve(|_| 40);
        let dir = folder();
        let cache = MediaCache::with_limit(Some(dir.clone()), LIMIT);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (heard, progress) = mpsc::channel();
        let task = runtime.spawn({
            let (cache, http) = (cache.clone(), server.http.clone());
            async move {
                let heard = Mutex::new(heard);
                let report = |p| {
                    let _ = heard.lock().send(p);
                };
                cache.fetch(&http, HELD, "clip.mp4", report).await
            }
        });
        let first: Progress = progress.recv().unwrap();
        assert_eq!(first.total, Some(1000));
        assert!(!files(&dir).is_empty(), "the partial file is there");
        task.abort();
        assert!(runtime.block_on(task).unwrap_err().is_cancelled());
        assert_eq!(files(&dir), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `clear` (a sign-out) empties the folder, and a download on its way
    /// then keeps nothing: the next account finds no file of this one.
    #[test]
    fn clear_empties_the_folder_and_a_download_meanwhile_keeps_nothing() {
        let server = serve(|_| 40);
        let dir = folder();
        let cache = MediaCache::with_limit(Some(dir.clone()), LIMIT);
        fetch(&cache, &server, A, "a.mp4");
        fetch(&cache, &server, B, "b.ogg");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (heard, progress) = mpsc::channel();
        let task = runtime.spawn({
            let (cache, http) = (cache.clone(), server.http.clone());
            async move {
                let heard = Mutex::new(heard);
                let report = |p| {
                    let _ = heard.lock().send(p);
                };
                cache.fetch(&http, HELD, "clip.mp4", report).await
            }
        });
        let _: Progress = progress.recv().unwrap();
        cache.clear();
        server.release.send(()).unwrap();
        let result = runtime.block_on(task).unwrap();
        assert!(matches!(result, Err(FetchError::Cleared)), "{result:?}");
        assert_eq!(files(&dir), Vec::<PathBuf>::new());
        fetch(&cache, &server, A, "a.mp4");
        let asked = server.asked.lock().clone();
        assert_eq!(
            asked.iter().filter(|p| p.ends_with(&A.to_string())).count(),
            2
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_and_its_files_are_the_users_only() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let server = serve(|_| 40);
        let dir = folder();
        // A folder an older run left readable by others.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cache = MediaCache::with_limit(Some(dir.clone()), LIMIT);
        let path = fetch(&cache, &server, A, "a.mp4");
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(mode(&path), 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A name from the server never leads out of the attachment's folder,
    /// nor hides as a partial file.
    #[test]
    fn a_hostile_name_stays_in_the_folder() {
        let server = serve(|_| 40);
        let dir = folder();
        let cache = MediaCache::with_limit(Some(dir.join("media")), LIMIT);
        let own = dir.join("media").join(A.to_string());
        for name in [
            "../../escape.mp4",
            "..\\..\\escape.mp4",
            "/etc/passwd",
            "C:\\Windows\\clip.mp4",
            ".hidden.mp4",
            "..",
            "",
        ] {
            let path = fetch(&cache, &server, A, name);
            assert_eq!(path.parent(), Some(own.as_path()), "{name}");
            assert!(path.is_file(), "{name}");
            assert!(!path.file_name().unwrap().to_string_lossy().starts_with('.'));
        }
        assert!(!dir.join("escape.mp4").exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_a_folder_nothing_is_fetched() {
        let server = serve(|_| 40);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result =
            runtime.block_on(MediaCache::default().fetch(&server.http, A, "a.mp4", |_| {}));
        assert!(matches!(
            result,
            Err(FetchError::Download(DownloadError::File(_)))
        ));
        assert!(server.asked.lock().is_empty());
    }

    #[test]
    fn server_file_names_are_safe() {
        assert_eq!(safe_file_name("Bericht 2026.pdf"), "Bericht 2026.pdf");
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("a\\b:c*?.txt"), "a_b_c__.txt");
        assert_eq!(safe_file_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_file_name("com1"), "_com1");
        assert_eq!(safe_file_name("..."), "Download");
        assert_eq!(safe_file_name("bild.png. "), "bild.png");
        assert_eq!(safe_file_name("x\u{0}y"), "x_y");
        assert_eq!(safe_file_name(&"a".repeat(300)).len(), 200);
        // Four bytes each: the cap is in bytes, at a character's end.
        let wide = safe_file_name(&"😀".repeat(100));
        assert_eq!(wide.len(), 200);
        assert_eq!(safe_file_name(&format!("a{}", "😀".repeat(100))).len(), 197);
    }

    /// A long name keeps the extension "Öffnen" was offered for: cutting
    /// it must not leave another type (here a program) at the end.
    #[test]
    fn a_long_name_keeps_its_extension() {
        let name = format!("{}.exe.mp4", "a".repeat(195));
        let safe = safe_file_name(&name);
        assert!(safe.ends_with(".mp4"), "{safe}");
        assert_eq!(safe.len(), 200);
        let wide = safe_file_name(&format!("{}.webm", "😀".repeat(100)));
        assert!(wide.ends_with("😀.webm") && wide.len() <= 200, "{wide}");
        // No extension, or one too long to be a type: cut as any name.
        assert_eq!(safe_file_name(&format!("x.{}", "b".repeat(300))).len(), 200);
    }
}
